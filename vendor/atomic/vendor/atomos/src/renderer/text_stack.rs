//! [`TextStack`] — the glyphon/cosmic-text machinery shared by every
//! [`super::Layer`]'s `draw_text`.
//!
//! `FontSystem`/`SwashCache`/`TextAtlas`/`Viewport` are one shared instance,
//! not one per layer: `FontSystem` is expensive to duplicate (it walks the
//! system font database once at startup), and `TextAtlas` (the rasterized
//! glyph bitmap cache) is specifically designed to back multiple
//! `TextRenderer`s at once. `TextRenderer` itself is *not* shared, though —
//! see [`TextStack::create_text_renderer`]'s doc for why one shared
//! `TextRenderer` across layers is actually unsound (a real crash this
//! renderer hit): each layer gets its own via that method.
//!
//! **Text is re-*prepared* every frame, but only re-*shaped* when its
//! content actually changes.** The prepare side is a hard constraint:
//! glyphon's `prepare()`/`render()` pair must run back-to-back for a given
//! layer (prepare uploads this frame's glyphs into the shared atlas;
//! render draws whatever was just uploaded), and since every layer's
//! render pass shares that one atlas, skipping `prepare()` for an
//! "unchanged" layer risks drawing glyphs a *different* layer's
//! `prepare()` already evicted. Shaping, though — the genuinely expensive
//! part (rustybuzz layout plus a fresh cosmic-text `Buffer`) — is cached
//! in [`TextStack::shape_cache`], keyed by shaping inputs only: text,
//! font, size and tracking. Span colors are supplied at glyph emission.
//! Position, alignment, and
//! the synthetic weight/width are placement/raster-time inputs and
//! deliberately *not* part of the key, so moving or fading text never
//! re-shapes. Entries unused for [`SHAPE_CACHE_EVICT_AFTER_FRAMES`]
//! frames are dropped by [`TextStack::advance_frame`], called once per
//! rendered frame — the cache is bounded by "distinct text visible
//! recently", which for an editor viewport is a few thousand small
//! buffers at most.

use std::collections::hash_map::{DefaultHasher, HashMap};
use std::hash::{Hash, Hasher};
use std::path::Path;

use glyphon::{
    Attrs, Buffer, Cache, Color as GlyphonColor, Family, FontSystem, LayoutGlyph, Metrics,
    Resolution, Shaping, SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport,
    fontdb,
};

use super::color::Color;
use super::draw_command::DrawCommand;
use super::font::Font;
use super::font_parameters::FontParameters;
use super::glyph_effects::{CellInk, EffectGlyphs, GlyphEffect, effect_advance_delta};
use super::text_span::TextSpan;
use super::{Alignment, HorizontalAlign, VerticalAlign};

/// Line height as a multiple of font size — matches the ratio the
/// original Phase-0 text spike used.
const LINE_HEIGHT_RATIO: f32 = 1.25;

/// How many frames a [`TextStack::shape_cache`] entry may go unused before
/// [`TextStack::advance_frame`] drops it. ~5 seconds at 60 Hz: long enough
/// that scrolling back to recently-seen text is still a hit, short enough
/// that one-off strings (a frame counter, a transient message) don't
/// accumulate forever.
const SHAPE_CACHE_EVICT_AFTER_FRAMES: u64 = 300;

/// How often [`TextStack::advance_frame`] calls `atlas.trim()` (bounding
/// the shared glyph atlas's memory growth) and bumps `atlas_generation`.
/// ~30 seconds at 60 Hz — infrequent enough that the "every layer with
/// text must re-prepare once" cost a trim forces (see
/// `LayerInner::rebuild_if_needed`) stays rare, frequent enough to reclaim
/// glyphs from long-idle sessions with heavy glyph churn (e.g. continuous
/// `FontParameters::weight`/`width` animation, which mints a new
/// `EffectGlyphKey` — and atlas entry — per distinct value).
const ATLAS_TRIM_INTERVAL_FRAMES: u64 = 1800;

/// One cached shaping result — see the module doc for what the cache key
/// covers and why.
struct CachedShape {
    buffer: Buffer,
    /// `TextStack::frame` value the entry was last requested on.
    last_used: u64,
}

#[derive(Clone)]
struct FontFace {
    family: String,
    weight: fontdb::Weight,
    stretch: fontdb::Stretch,
    style: fontdb::Style,
}

impl FontFace {
    fn registered(face: &fontdb::FaceInfo) -> Option<Self> {
        Some(Self {
            family: face.families.first()?.0.clone(),
            weight: face.weight,
            stretch: face.stretch,
            style: face.style,
        })
    }

    fn attrs(&self) -> Attrs<'_> {
        Attrs::new()
            .family(font_family(&self.family))
            .weight(self.weight)
            .stretch(self.stretch)
            .style(self.style)
    }
}

pub(super) struct TextStack {
    font_system: FontSystem,
    swash_cache: SwashCache,
    atlas: TextAtlas,
    viewport: Viewport,
    effect_glyphs: EffectGlyphs,
    // Kept to rebuild `atlas` when the glyph-ID space is recycled.
    glyph_cache: Cache,
    format: wgpu::TextureFormat,
    // Resolved face for each `Font::Bytes`/`Font::File`
    // — `None` means registration failed (logged once, at registration
    // time). `Font::Named` never needs an entry; it's already a name.
    registered_fonts: HashMap<Font, Option<FontFace>>,
    // Every `TextArea` draws through `custom_glyphs` (so `FontParameters`'
    // weight/width apply uniformly, even at the neutral 0.0/1.0 defaults),
    // so every `TextArea` needs a `buffer` field despite never using its
    // glyphs directly. One permanently-empty `Buffer` shared by all of
    // them, rather than allocating a fresh empty one per `draw_text` call.
    blank_buffer: Buffer,
    // Shaped-buffer cache — see the module doc. Keyed by a hash of the
    // shaping inputs ([`shaped_text_key`]/[`shaped_spans_key`]).
    shape_cache: HashMap<u64, CachedShape>,
    // Frame clock for `shape_cache` eviction, bumped once per rendered
    // frame by [`TextStack::advance_frame`].
    frame: u64,
    // Bumped every [`ATLAS_TRIM_INTERVAL_FRAMES`] frames, each time
    // `advance_frame` calls `atlas.trim()`. A `LayerInner` compares this
    // against the generation it last successfully prepared under — a
    // mismatch means the atlas may have evicted glyphs it depends on since
    // then (trim clears glyphon's "in use" protection set), so it must
    // re-prepare even if its own text content hasn't changed. See
    // `LayerInner::rebuild_if_needed`'s skip-prepare logic.
    atlas_generation: u64,
    // The MSAA sample count every `Layer`'s pipelines use — resolved once
    // by `Renderer::new` via `pick_msaa_sample_count` and threaded in here
    // so `create_text_renderer` (called later, per layer) can match it;
    // glyphon's `TextRenderer` must be built against the same sample count
    // as the render pass it draws into.
    msaa_sample_count: u32,
}

impl TextStack {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        size: (u32, u32),
        msaa_sample_count: u32,
    ) -> Self {
        // `FontSystem::new` walks the system font database; on cold caches
        // it can take a second — paid once, here, not per layer.
        let mut font_system = FontSystem::new();
        let swash_cache = SwashCache::new();
        // `Cache` holds the shared pipeline/bind group layouts a `TextAtlas`
        // and `Viewport` are built from — sharing it (rather than the atlas
        // itself, which is per-`TextRenderer`) is glyphon's own intended
        // pattern for multiple text-drawing surfaces.
        let glyph_cache = Cache::new(device);
        let atlas = TextAtlas::new(device, queue, &glyph_cache, format);
        let mut viewport = Viewport::new(device, &glyph_cache);
        viewport.update(
            queue,
            Resolution {
                width: size.0,
                height: size.1,
            },
        );

        let blank_buffer = build_buffer(
            &mut font_system,
            "",
            &Attrs::new(),
            text_metrics(&FontParameters::new(16.0)),
            None,
        );

        Self {
            font_system,
            swash_cache,
            atlas,
            viewport,
            effect_glyphs: EffectGlyphs::new(),
            glyph_cache,
            format,
            registered_fonts: HashMap::new(),
            blank_buffer,
            shape_cache: HashMap::new(),
            frame: 0,
            atlas_generation: 0,
            msaa_sample_count,
        }
    }

    /// Advance the shape-cache clock (dropping entries unused for
    /// [`SHAPE_CACHE_EVICT_AFTER_FRAMES`] frames) and, every
    /// [`ATLAS_TRIM_INTERVAL_FRAMES`] frames, trim the shared glyph atlas
    /// and bump `atlas_generation`. Called once per rendered frame by
    /// `Renderer::render` (not per layer — several layers share this stack
    /// within one frame).
    pub(super) fn advance_frame(&mut self) {
        self.frame += 1;
        let frame = self.frame;
        self.shape_cache
            .retain(|_, entry| frame - entry.last_used <= SHAPE_CACHE_EVICT_AFTER_FRAMES);

        if frame.is_multiple_of(ATLAS_TRIM_INTERVAL_FRAMES) {
            self.atlas.trim();
            self.atlas_generation += 1;
        }
    }

    /// Discard every rasterized glyph and the atlas holding them, then
    /// bump `atlas_generation` so every layer re-prepares its text. The IDs
    /// and the atlas are only ever dropped together; see [`EffectGlyphs`].
    pub(super) fn reset_glyph_atlas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        self.effect_glyphs.reset();
        self.atlas = TextAtlas::new(device, queue, &self.glyph_cache, self.format);
        self.atlas_generation += 1;
    }

    #[cfg(test)]
    pub(super) fn set_glyph_ids_in_use_for_test(&mut self, in_use: usize) {
        self.effect_glyphs.set_next_id_for_test(in_use);
    }

    #[cfg(test)]
    pub(super) fn glyph_ids_in_use_for_test(&self) -> usize {
        self.effect_glyphs.next_id_for_test()
    }

    /// Current atlas protection epoch — see the `atlas_generation` field
    /// doc. Compared by [`super::layer::LayerInner`] against the
    /// generation it last successfully prepared under.
    pub(super) fn atlas_generation(&self) -> u64 {
        self.atlas_generation
    }

    /// Build a new [`TextRenderer`] registered against this stack's shared
    /// [`TextAtlas`] — one per [`super::Layer`], not one shared instance.
    ///
    /// A `TextRenderer` owns exactly one vertex buffer, and
    /// `prepare_with_custom` calls `.destroy()` on it *immediately*
    /// (synchronously, not deferred to whenever the GPU actually gets
    /// around to it) when it needs to grow — see glyphon's
    /// `text_render.rs`. `render_frame` records every layer's render pass
    /// into one shared `wgpu::CommandEncoder` that isn't submitted until
    /// the whole frame is done, so if every layer shared one
    /// `TextRenderer`, an earlier layer's already-recorded
    /// `set_vertex_buffer` could end up pointing at a buffer a *later*
    /// layer's `prepare_with_custom` destroyed before the frame ever
    /// submits — a real crash this renderer hit as soon as more than one
    /// layer drew text in the same frame. Giving each layer its own
    /// `TextRenderer` (own vertex buffer) sidesteps this entirely, while
    /// the actually-expensive-to-duplicate state (`FontSystem`'s font
    /// database, `TextAtlas`'s rasterized glyph bitmaps) stays shared —
    /// `TextAtlas` is specifically designed to back multiple
    /// `TextRenderer`s at once (`TextRenderer::new` takes `&mut TextAtlas`
    /// for exactly this reason).
    pub(super) fn create_text_renderer(&mut self, device: &wgpu::Device) -> TextRenderer {
        TextRenderer::new(
            &mut self.atlas,
            device,
            wgpu::MultisampleState {
                count: self.msaa_sample_count,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            Some(super::layer::content_stencil_state()),
        )
    }

    pub(super) fn resize(&mut self, queue: &wgpu::Queue, size: (u32, u32)) {
        self.viewport.update(
            queue,
            Resolution {
                width: size.0,
                height: size.1,
            },
        );
    }

    /// Measure the pixel size `text` would occupy shaped with `font`/
    /// `font_parameters`, before any [`Alignment`] offset is applied — the
    /// same measurement [`TextStack::prepare_layer`] uses internally to
    /// resolve alignment (and the same shape cache, so measuring text that
    /// is also drawn this frame shapes it once, not twice). Exposed via
    /// [`super::Layer::get_text_size`].
    pub(super) fn measure(
        &mut self,
        text: &str,
        font: &Font,
        font_parameters: &FontParameters,
        wrap_width: Option<f32>,
    ) -> (f32, f32) {
        let key = self.ensure_shaped(text, font, font_parameters, wrap_width);
        let effect = GlyphEffect::from(font_parameters);
        measure_shaped_buffer_with(&self.shape_cache[&key].buffer, |_| effect)
    }

    pub(super) fn text_ink_bounds(
        &mut self,
        text: &str,
        font: &Font,
        parameters: &FontParameters,
        wrap_width: Option<f32>,
        position: [f32; 2],
        alignment: Alignment,
    ) -> Option<[f32; 4]> {
        let key = self.ensure_shaped(text, font, parameters, wrap_width);
        let effect = GlyphEffect::from(parameters);
        let buffer = &self.shape_cache[&key].buffer;
        let (width, height) = measure_shaped_buffer_with(buffer, |_| effect);
        let anchored = apply_alignment(position, alignment, width, height);
        self.effect_glyphs.ink_bounds(
            &mut self.font_system,
            buffer,
            (anchored[0], anchored[1]),
            None,
            effect,
        )
    }

    /// The rectangle (`[min_x, min_y, max_x, max_y]`, physical pixels) a
    /// text command's glyphs ink, or `None` for a command that draws nothing
    /// (or is not text). Shares the shape cache and glyph bitmap cache with
    /// [`TextStack::prepare_layer`], so a command bounded here and prepared
    /// later is shaped and rasterized once.
    pub(super) fn ink_bounds(&mut self, command: &DrawCommand) -> Option<[f32; 4]> {
        match command {
            DrawCommand::Text {
                text,
                position,
                font,
                font_parameters,
                alignment,
                wrap_width,
                ..
            } => self.text_ink_bounds(
                text,
                font,
                font_parameters,
                *wrap_width,
                *position,
                *alignment,
            ),
            DrawCommand::StyledText {
                cells,
                spans,
                position,
                alignment,
                wrap_width,
                ..
            } => {
                let key = self.ensure_shaped_spans(spans, *wrap_width, cells.is_some());
                let span_effects: Vec<GlyphEffect> = spans
                    .iter()
                    .map(|span| GlyphEffect::from(&span.font_parameters))
                    .collect();
                let TextStack {
                    shape_cache,
                    font_system,
                    effect_glyphs,
                    ..
                } = self;
                let buffer = &shape_cache[&key].buffer;
                if let Some(cells) = cells {
                    let glyphs = effect_glyphs.cell_glyphs(
                        font_system,
                        buffer,
                        (position[0], position[1]),
                        spans,
                        &cells.columns,
                        cells.width,
                        false,
                        CellInk {
                            opacity: cells.ink.as_deref().unwrap_or_default(),
                            capture: None,
                        },
                    );
                    return glyphs
                        .iter()
                        .map(|g| [g.left, g.top, g.left + g.width, g.top + g.height])
                        .reduce(|a, b| {
                            [
                                a[0].min(b[0]),
                                a[1].min(b[1]),
                                a[2].max(b[2]),
                                a[3].max(b[3]),
                            ]
                        });
                }
                let (width, height) = measure_shaped_buffer_with(buffer, |glyph| {
                    span_effects
                        .get(glyph.metadata)
                        .copied()
                        .unwrap_or(GlyphEffect::NEUTRAL)
                });
                let anchored = apply_alignment(*position, *alignment, width, height);
                effect_glyphs.ink_bounds(
                    font_system,
                    buffer,
                    (anchored[0], anchored[1]),
                    Some(&span_effects),
                    GlyphEffect::NEUTRAL,
                )
            }
            _ => None,
        }
    }

    /// The interaction geometry of one `draw_text`-style string, in
    /// physical pixels (the caller converts to logical).
    pub(super) fn layout(
        &mut self,
        text: &str,
        font: &Font,
        font_parameters: &FontParameters,
        wrap_width: Option<f32>,
    ) -> super::text_layout::TextLayout {
        let key = self.ensure_shaped(text, font, font_parameters, wrap_width);
        let effect = GlyphEffect::from(font_parameters);
        super::text_layout::TextLayout::from_buffer(&self.shape_cache[&key].buffer, text, |_| {
            effect
        })
    }

    /// [`TextStack::layout`] for a span list: offsets index the spans'
    /// concatenated text, and each glyph takes its own span's synthetic
    /// effect.
    pub(super) fn layout_spans(
        &mut self,
        spans: &[TextSpan],
        wrap_width: Option<f32>,
    ) -> super::text_layout::TextLayout {
        let key = self.ensure_shaped_spans(spans, wrap_width, false);
        let text: String = spans.iter().map(|span| span.text.as_str()).collect();
        let span_effects: Vec<GlyphEffect> = spans
            .iter()
            .map(|span| GlyphEffect::from(&span.font_parameters))
            .collect();
        super::text_layout::TextLayout::from_buffer(
            &self.shape_cache[&key].buffer,
            &text,
            |glyph| {
                span_effects
                    .get(glyph.metadata)
                    .copied()
                    .unwrap_or(GlyphEffect::NEUTRAL)
            },
        )
    }

    /// Look up (or shape and insert) the cached buffer for one
    /// `draw_text`-style string, returning its cache key. The entry is
    /// stamped with the current frame either way.
    fn ensure_shaped(
        &mut self,
        text: &str,
        font: &Font,
        font_parameters: &FontParameters,
        wrap_width: Option<f32>,
    ) -> u64 {
        let wrap_width = sanitize_wrap(wrap_width);
        let key = shaped_text_key(text, font, font_parameters, wrap_width);
        let frame = self.frame;
        if let Some(entry) = self.shape_cache.get_mut(&key) {
            entry.last_used = frame;
            return key;
        }
        let buffer = self.shape(text, font, font_parameters, wrap_width);
        self.shape_cache.insert(
            key,
            CachedShape {
                buffer,
                last_used: frame,
            },
        );
        key
    }

    /// [`TextStack::ensure_shaped`], for a `draw_styled_text` span list.
    fn ensure_shaped_spans(
        &mut self,
        spans: &[TextSpan],
        wrap_width: Option<f32>,
        cells: bool,
    ) -> u64 {
        let wrap_width = sanitize_wrap(wrap_width);
        let split = cells && super::glyph_effects::split_cell_spans(spans);
        let key = shaped_spans_key(spans, wrap_width, split);
        let frame = self.frame;
        if let Some(entry) = self.shape_cache.get_mut(&key) {
            entry.last_used = frame;
            return key;
        }
        let buffer = self.shape_spans(spans, wrap_width, split);
        self.shape_cache.insert(
            key,
            CachedShape {
                buffer,
                last_used: frame,
            },
        );
        key
    }

    /// Resolve the face properties as well as the family so embedded faces
    /// sharing a family can select different weights.
    fn resolve_face(&mut self, font: &Font) -> Option<FontFace> {
        let Font::Named(name) = font else {
            if let Some(cached) = self.registered_fonts.get(font) {
                return cached.clone();
            }
            let resolved = match font {
                Font::Bytes(bytes) => register_font_bytes(self.font_system.db_mut(), bytes),
                Font::File(path) => match register_font_file(self.font_system.db_mut(), path) {
                    Ok(name) => name,
                    Err(e) => {
                        log::warn!("failed to load font {}: {e}", path.display());
                        None
                    }
                },
                Font::Loaded(data, index) => {
                    let alias = format!("@atomos-loaded-{}", self.registered_fonts.len());
                    register_loaded_face(self.font_system.db_mut(), data.clone(), *index, alias)
                }
                Font::Named(_) | Font::Features(..) => unreachable!(),
            };
            self.registered_fonts.insert(font.clone(), resolved.clone());
            return resolved;
        };
        Some(FontFace {
            family: name.clone(),
            weight: fontdb::Weight::NORMAL,
            stretch: fontdb::Stretch::Normal,
            style: fontdb::Style::Normal,
        })
    }

    fn shape(
        &mut self,
        text: &str,
        font: &Font,
        font_parameters: &FontParameters,
        wrap_width: Option<f32>,
    ) -> Buffer {
        let face = self.resolve_face(font.source_and_features().0);
        let attrs = shaping_attrs(face.as_ref(), font).letter_spacing(font_parameters.tracking);
        build_buffer(
            &mut self.font_system,
            text,
            &attrs,
            text_metrics(font_parameters),
            wrap_width,
        )
    }

    /// Measure the combined bounding box `spans` would occupy shaped
    /// together, before any [`Alignment`] offset — the spans counterpart to
    /// [`TextStack::measure`], sharing the same shape cache. Exposed via
    /// [`super::Layer::get_styled_text_size`].
    pub(super) fn measure_spans(
        &mut self,
        spans: &[TextSpan],
        wrap_width: Option<f32>,
    ) -> (f32, f32) {
        let key = self.ensure_shaped_spans(spans, wrap_width, false);
        let span_effects: Vec<GlyphEffect> = spans
            .iter()
            .map(|span| GlyphEffect::from(&span.font_parameters))
            .collect();
        measure_shaped_buffer_with(&self.shape_cache[&key].buffer, |glyph| {
            span_effects
                .get(glyph.metadata)
                .copied()
                .unwrap_or(GlyphEffect::NEUTRAL)
        })
    }

    /// Like [`TextStack::shape`], but for [`TextSpan`]s: every span is
    /// shaped together as a single cosmic-text rich-text buffer (one shape
    /// operation for the whole run, not one per span — the entire point of
    /// `draw_styled_text`), each keeping its own font/size/tracking/color.
    /// `weight`/`width` (this renderer's synthetic faux-bold/condense) have
    /// no native per-span cosmic-text attribute and don't participate in
    /// shaping at all — callers rebuild the per-span [`GlyphEffect`] table
    /// themselves and recover each glyph's current effect and color via its
    /// `Attrs::metadata` span index. Size and tracking affect shaping; color
    /// changes reuse that geometry and are applied during glyph emission.
    fn shape_spans(&mut self, spans: &[TextSpan], wrap_width: Option<f32>, split: bool) -> Buffer {
        let faces: Vec<_> = spans
            .iter()
            .map(|span| self.resolve_face(span.font.source_and_features().0))
            .collect();

        let attrs_per_span: Vec<Attrs> = spans
            .iter()
            .zip(&faces)
            .enumerate()
            .map(|(index, (span, face))| {
                let mut attrs = shaping_attrs(face.as_ref(), &span.font)
                    .letter_spacing(span.font_parameters.tracking)
                    .metrics(text_metrics(&span.font_parameters));
                let Color::Solid(rgba) = span.color else {
                    unreachable!(
                        "draw_styled_text only accepts Color::Solid, enforced in Layer::draw_styled_text"
                    );
                };
                attrs = attrs.color(GlyphonColor::rgba(rgba[0], rgba[1], rgba[2], rgba[3]));
                attrs = attrs.metadata(index);
                attrs
            })
            .collect();

        // Only used as the buffer's initial/default metrics — every span
        // above carries its own `Attrs::metrics` override, so this never
        // actually applies to rendered glyphs. Just needs to be non-zero.
        let default = spans
            .first()
            .map_or(FontParameters::new(16.0), |span| span.font_parameters);
        let mut buffer = Buffer::new(&mut self.font_system, text_metrics(&default));
        {
            let mut borrowed = buffer.borrow_with(&mut self.font_system);
            borrowed.set_size(wrap_width, None);
            let runs =
                spans
                    .iter()
                    .zip(&attrs_per_span)
                    .enumerate()
                    .flat_map(|(i, (span, attrs))| {
                        let separator = (split && i != 0)
                            .then(|| (super::glyph_effects::CELL_SPAN_SEPARATOR, attrs.clone()));
                        separator
                            .into_iter()
                            .chain(std::iter::once((span.text.as_str(), attrs.clone())))
                    });
            borrowed.set_rich_text(runs, &Attrs::new(), Shaping::Advanced, None);
            borrowed.shape_until_scroll(true);
        }
        buffer
    }

    pub(super) fn cell_masks(
        &mut self,
        spans: &[TextSpan],
        columns: &[u32],
        width: f32,
        position: (f32, f32),
        column: u32,
    ) -> Vec<super::GlyphMask> {
        if spans.is_empty() || spans.len() != columns.len() {
            return Vec::new();
        }
        let key = self.ensure_shaped_spans(spans, None, true);
        let mut masks = Vec::new();
        self.effect_glyphs.cell_glyphs(
            &mut self.font_system,
            &self.shape_cache[&key].buffer,
            position,
            spans,
            columns,
            width,
            false,
            CellInk {
                opacity: &[],
                capture: Some((column, &mut masks)),
            },
        );
        masks
    }

    pub(super) fn styled_masks(
        &mut self,
        spans: &[TextSpan],
        position: (f32, f32),
        byte: u32,
    ) -> Vec<super::GlyphMask> {
        if spans.is_empty() {
            return Vec::new();
        }
        let key = self.ensure_shaped_spans(spans, None, false);
        let mut masks = Vec::new();
        self.effect_glyphs.layout_to_custom_glyphs_spans(
            &mut self.font_system,
            &self.shape_cache[&key].buffer,
            position,
            spans,
            CellInk {
                opacity: &[],
                capture: Some((byte, &mut masks)),
            },
        );
        masks
    }

    /// Shape and rasterize every `DrawCommand::Text`/`StyledText` in
    /// `commands`, then hand the resulting glyphs to `text_renderer` (the
    /// caller `Layer`'s own — see [`TextStack::create_text_renderer`]) —
    /// called once per layer, immediately before that layer's own render
    /// pass (see the module doc for why the ordering matters). Layers with
    /// no text commands still call this (with an empty batch), so stale
    /// glyphs from a previous frame don't linger.
    pub(super) fn prepare_layer(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        commands: &[DrawCommand],
        text_renderer: &mut TextRenderer,
    ) -> Result<(), glyphon::PrepareError> {
        // Recycle the glyph-ID space (and the bitmaps behind it) before it
        // can run out. glyphon keys atlas entries by these `u16` IDs, so IDs
        // are only reusable if the atlas is rebuilt in the same step; bumping
        // the generation makes every layer re-prepare against the new one.
        if self.effect_glyphs.needs_reset() {
            self.reset_glyph_atlas(device, queue);
        }

        let mut all_glyphs = Vec::new();
        for command in commands {
            match command {
                DrawCommand::Text {
                    text,
                    position,
                    font,
                    font_parameters,
                    alignment,
                    color,
                    wrap_width,
                } => {
                    let key = self.ensure_shaped(text, font, font_parameters, *wrap_width);
                    let effect = GlyphEffect::from(font_parameters);
                    let rgba = match color {
                        Color::Solid(rgba) => *rgba,
                        _ => {
                            debug_assert!(
                                false,
                                "draw_text only supports Color::Solid — falling back to opaque white"
                            );
                            [0xFF, 0xFF, 0xFF, 0xFF]
                        }
                    };
                    // Destructured so the cached buffer (immutable) and
                    // `font_system`/`effect_glyphs` (mutable) borrows are
                    // visibly disjoint fields of `self`.
                    let TextStack {
                        shape_cache,
                        font_system,
                        effect_glyphs,
                        ..
                    } = self;
                    let buffer = &shape_cache[&key].buffer;
                    let (width, height) = measure_shaped_buffer_with(buffer, |_| effect);
                    let anchored = apply_alignment(*position, *alignment, width, height);
                    let glyphs = effect_glyphs.layout_to_custom_glyphs(
                        font_system,
                        buffer,
                        (anchored[0], anchored[1]),
                        effect,
                        rgba,
                    );
                    all_glyphs.push(glyphs);
                }
                DrawCommand::StyledText {
                    cells,
                    byte_ink,
                    spans,
                    position,
                    alignment,
                    wrap_width,
                } => {
                    let key = self.ensure_shaped_spans(spans, *wrap_width, cells.is_some());
                    let span_effects: Vec<GlyphEffect> = spans
                        .iter()
                        .map(|span| GlyphEffect::from(&span.font_parameters))
                        .collect();
                    let TextStack {
                        shape_cache,
                        font_system,
                        effect_glyphs,
                        ..
                    } = self;
                    let buffer = &shape_cache[&key].buffer;
                    if let Some(cells) = cells {
                        all_glyphs.push(effect_glyphs.cell_glyphs(
                            font_system,
                            buffer,
                            (position[0], position[1]),
                            spans,
                            &cells.columns,
                            cells.width,
                            true,
                            CellInk {
                                opacity: cells.ink.as_deref().unwrap_or_default(),
                                capture: None,
                            },
                        ));
                        continue;
                    }
                    let (width, height) = measure_shaped_buffer_with(buffer, |glyph| {
                        span_effects
                            .get(glyph.metadata)
                            .copied()
                            .unwrap_or(GlyphEffect::NEUTRAL)
                    });
                    let anchored = apply_alignment(*position, *alignment, width, height);
                    let glyphs = effect_glyphs.layout_to_custom_glyphs_spans(
                        font_system,
                        buffer,
                        (anchored[0], anchored[1]),
                        spans,
                        CellInk {
                            opacity: byte_ink.as_deref().unwrap_or_default(),
                            capture: None,
                        },
                    );
                    all_glyphs.push(glyphs);
                }
                _ => continue,
            }
        }

        let text_areas = all_glyphs.iter().map(|glyphs| TextArea {
            buffer: &self.blank_buffer,
            left: 0.0,
            top: 0.0,
            scale: 1.0,
            bounds: TextBounds::default(),
            default_color: GlyphonColor::rgb(0xFF, 0xFF, 0xFF),
            custom_glyphs: glyphs,
        });

        // `effect_glyphs` is bound as a local so the closure below captures
        // just this reference, not `self` — `self.font_system`/`self.atlas`
        // need their own simultaneous `&mut self` borrows below.
        let effect_glyphs = &self.effect_glyphs;
        text_renderer.prepare_with_custom(
            device,
            queue,
            &mut self.font_system,
            &mut self.atlas,
            &self.viewport,
            text_areas,
            &mut self.swash_cache,
            |request| effect_glyphs.rasterize(request),
        )
    }

    /// Draw whatever [`TextStack::prepare_layer`] just uploaded into
    /// `text_renderer` (the caller `Layer`'s own) into the currently active
    /// render pass.
    pub(super) fn render(
        &self,
        text_renderer: &TextRenderer,
        rpass: &mut wgpu::RenderPass<'_>,
    ) -> Result<(), glyphon::RenderError> {
        text_renderer.render(&self.atlas, &self.viewport, rpass)
    }
}

/// Shape-cache key for one `draw_text` string: exactly the inputs
/// [`TextStack::shape`] reads, nothing more. Weight/width/color/position/
/// alignment are deliberately absent — they're applied per glyph at
/// placement/raster time, so changing them (fading, moving) must stay a
/// cache hit.
fn shaped_text_key(
    text: &str,
    font: &Font,
    font_parameters: &FontParameters,
    wrap_width: Option<f32>,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write_u8(0); // namespace tag vs. `shaped_spans_key`
    hasher.write_u32(wrap_width.map_or(u32::MAX, f32::to_bits));
    text.hash(&mut hasher);
    font.hash(&mut hasher);
    hasher.write_u32(font_parameters.size.to_bits());
    hasher.write_u32(text_metrics(font_parameters).line_height.to_bits());
    hasher.write_u32(font_parameters.tracking.to_bits());
    hasher.finish()
}

/// Shape-cache key for styled text. Span colours are supplied at glyph
/// emission, so theme crossfades and fades reuse the same shaped buffers.
fn shaped_spans_key(spans: &[TextSpan], wrap_width: Option<f32>, split: bool) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write_u8(1); // namespace tag vs. `shaped_text_key`
    hasher.write_u32(wrap_width.map_or(u32::MAX, f32::to_bits));
    split.hash(&mut hasher);
    hasher.write_usize(spans.len());
    for span in spans {
        span.text.hash(&mut hasher);
        span.font.hash(&mut hasher);
        hasher.write_u32(span.font_parameters.size.to_bits());
        hasher.write_u32(text_metrics(&span.font_parameters).line_height.to_bits());
        hasher.write_u32(span.font_parameters.tracking.to_bits());
    }
    hasher.finish()
}

/// A usable wrap width: finite and non-negative, or `None` for no wrapping.
/// Normalised before it reaches the shape-cache key so `-0.0` and `0.0`
/// (or any NaN) share an entry.
fn sanitize_wrap(wrap_width: Option<f32>) -> Option<f32> {
    wrap_width
        .filter(|w| w.is_finite())
        .map(|w| w.max(0.0) + 0.0)
}

fn text_metrics(parameters: &FontParameters) -> Metrics {
    let size = parameters.size;
    let height = parameters
        .line_height
        .filter(|height| height.is_finite() && *height > 0.0);
    Metrics::new(size, height.unwrap_or(size * LINE_HEIGHT_RATIO))
}

fn build_buffer(
    font_system: &mut FontSystem,
    text: &str,
    attrs: &Attrs,
    metrics: Metrics,
    wrap_width: Option<f32>,
) -> Buffer {
    let mut buffer = Buffer::new(font_system, metrics);
    {
        let mut borrowed = buffer.borrow_with(font_system);
        borrowed.set_size(wrap_width, None);
        borrowed.set_text(text, attrs, Shaping::Advanced, None);
        borrowed.shape_until_scroll(true);
    }
    buffer
}

/// Total width (widest line) and height (bottom edge of the last line) of
/// an already-shaped buffer, *including* the per-glyph advance corrections
/// the synthetic `weight`/`width` effects introduce at render time
/// (`effect` returns a glyph's `(embolden, condense)` — see
/// [`effect_advance_delta`]). Without these deltas, a line ending in bold
/// glyphs would measure narrower than it renders (and a condensed line
/// wider), breaking `Alignment::Center`/`Right` and `get_text_size`-sized
/// boxes.
fn measure_shaped_buffer_with(
    buffer: &Buffer,
    mut effect: impl FnMut(&LayoutGlyph) -> GlyphEffect,
) -> (f32, f32) {
    let mut width: f32 = 0.0;
    let mut height: f32 = 0.0;
    for run in buffer.layout_runs() {
        let mut delta: f32 = 0.0;
        for glyph in run.glyphs {
            let effect = effect(glyph);
            delta += effect_advance_delta(effect.embolden.max(0.0), effect.condense, glyph.w);
        }
        width = width.max(run.line_w + delta);
        height = height.max(run.line_top + run.line_height);
    }
    (width, height)
}

/// Shift an anchor position so it represents `alignment`'s point of a
/// `width` x `height` box instead of always its top-left.
fn apply_alignment(position: [f32; 2], alignment: Alignment, width: f32, height: f32) -> [f32; 2] {
    let dx = match alignment.horizontal {
        HorizontalAlign::Left => 0.0,
        HorizontalAlign::Center => -width / 2.0,
        HorizontalAlign::Right => -width,
    };
    let dy = match alignment.vertical {
        VerticalAlign::Top => 0.0,
        VerticalAlign::Center => -height / 2.0,
        VerticalAlign::Bottom => -height,
    };
    [position[0] + dx, position[1] + dy]
}

fn shaping_attrs<'a>(face: Option<&'a FontFace>, font: &Font) -> Attrs<'a> {
    let mut features = glyphon::cosmic_text::FontFeatures::new();
    for super::FontFeature(tag, value) in font.source_and_features().1 {
        features.set(glyphon::cosmic_text::FeatureTag::new(tag), *value);
    }
    face.map_or_else(Attrs::new, FontFace::attrs)
        .font_features(features)
}

/// Register the exact face, even when another installed font has the same
/// family and weight. A new byte snapshot gets a new family for hot reloads.
fn register_loaded_face(
    db: &mut fontdb::Database,
    data: std::sync::Arc<Vec<u8>>,
    index: u32,
    alias: String,
) -> Option<FontFace> {
    let ids = db.load_font_source(fontdb::Source::Binary(data));
    let selected = ids
        .iter()
        .find_map(|&id| db.face(id).filter(|face| face.index == index).cloned());
    for id in ids {
        db.remove_face(id);
    }
    let mut face = selected?;
    face.families
        .insert(0, (alias, fontdb::Language::English_UnitedStates));
    let resolved = FontFace::registered(&face);
    db.push_face_info(face);
    resolved
}

/// Register font bytes with `db` if not already present, returning the
/// resolved face properties. Discovers the face by diffing
/// `db`'s faces before/after — `load_font_data` doesn't return the ID(s) it
/// added directly.
fn register_font_bytes(db: &mut fontdb::Database, bytes: &'static [u8]) -> Option<FontFace> {
    let before: std::collections::HashSet<fontdb::ID> = db.faces().map(|f| f.id).collect();
    db.load_font_data(bytes.to_vec());
    db.faces()
        .find(|f| !before.contains(&f.id))
        .and_then(FontFace::registered)
}

/// [`register_font_bytes`], loading from a file instead.
fn register_font_file(
    db: &mut fontdb::Database,
    path: &Path,
) -> Result<Option<FontFace>, std::io::Error> {
    let before: std::collections::HashSet<fontdb::ID> = db.faces().map(|f| f.id).collect();
    db.load_font_file(path)?;
    Ok(db
        .faces()
        .find(|f| !before.contains(&f.id))
        .and_then(FontFace::registered))
}

// Named generic families must use cosmic-text's generic selector. Treating
// "monospace" as a literal installed family silently falls back to sans.
fn font_family(name: &str) -> Family<'_> {
    match name {
        "monospace" => Family::Monospace,
        "sans-serif" => Family::SansSerif,
        "serif" => Family::Serif,
        _ => Family::Name(name),
    }
}
