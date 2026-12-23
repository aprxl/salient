//! What a screen draws into: lists of operations per pane, the clickable
//! places, and the textures behind them. Layout and hit testing need no GPU.

use super::{
    Action,
    fonts::{self, Face},
    kit::{
        bitmap::{Bitmap, Rgb},
        materials::{self, Edge, MARGIN, Sheet},
    },
};
use atomos::renderer::{
    Alignment, Color, HorizontalAlign, Layer, Pixels, Rounding, TextSpan, VerticalAlign,
};
use std::collections::HashMap;

/// An area in interface units.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, p: [f32; 2]) -> bool {
        p[0] >= self.x && p[1] >= self.y && p[0] < self.x + self.w && p[1] < self.y + self.h
    }

    pub fn inset(&self, by: f32) -> Self {
        Self::new(self.x + by, self.y + by, self.w - 2. * by, self.h - 2. * by)
    }

    pub fn centre(&self) -> [f32; 2] {
        [self.x + self.w * 0.5, self.y + self.h * 0.5]
    }

    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
}

/// A clickable place.
#[derive(Clone, Debug)]
pub struct Hit {
    pub rect: Rect,
    pub action: Action,
    /// Why it cannot be used, if it cannot.
    pub refused: Option<String>,
}

#[derive(Clone, PartialEq)]
pub enum Op {
    Image {
        pixels: Pixels,
        rect: Rect,
        tint: [u8; 4],
    },
    Poly {
        points: Vec<[f32; 2]>,
        color: [u8; 4],
    },
    Disc {
        at: [f32; 2],
        radius: f32,
        color: [u8; 4],
    },
    /// `at` is the left, centre or right of the top of the line.
    Text {
        text: String,
        at: [f32; 2],
        size: f32,
        face: Face,
        color: [u8; 4],
        align: Align,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Centre,
    Right,
}

/// Panes from the bottom up. Each is a layer of its own so that changing ink
/// does not send the paper under it to the GPU again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// Threatened ground, under the names.
    Danger,
    /// Names on the map.
    Labels,
    /// Missiles in the air: alone, for they move every frame.
    Darts,
    /// Warning boards, over the names and under the panels.
    Signs,
    /// Paper, wood and brass.
    Base,
    /// What is written and moving on them.
    Ink,
    /// The minimap, which changes on its own rhythm.
    Chart,
    ChartInk,
    /// Anything that lies over the rest.
    PopBase,
    PopInk,
}

pub const PANES: usize = 10;
/// The smallest lettering, in interface units.
pub const SMALLEST: f32 = 11.5;

impl Op {
    /// The same, `by` times as large about the screen's corner.
    pub fn enlarge(&mut self, by: f32) {
        let grow = |p: &mut [f32; 2]| *p = p.map(|v| v * by);
        match self {
            Op::Image { rect, .. } => {
                *rect = Rect::new(rect.x * by, rect.y * by, rect.w * by, rect.h * by);
            }
            Op::Poly { points, .. } => points.iter_mut().for_each(grow),
            Op::Disc { at, radius, .. } => {
                grow(at);
                *radius *= by;
            }
            Op::Text { at, size, .. } => {
                grow(at);
                *size *= by;
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Paper(u32, u32, Sheet, Edge, u32),
    Wood(u32, u32, bool, u32),
    Brass(u32, u32, bool, u32),
    Counter(u32, Rgb, bool, u32),
    Knob(u32, u32),
    Pin,
    Stamp(String, u32, Rgb, i32),
    Hazard(u32, u32),
}

/// Textures already drawn at the current scale.
#[derive(Default)]
pub struct Cache {
    made: HashMap<Key, (Pixels, [f32; 2])>,
    scale: f32,
    /// A layer used only to rasterize lettering for the stamps. Without one,
    /// as in layout tests, stamps are bare frames.
    pub scribe: Option<Layer>,
}

impl Cache {
    /// Textures held.
    pub fn len(&self) -> usize {
        self.made.len()
    }

    pub fn is_empty(&self) -> bool {
        self.made.is_empty()
    }
}

const CACHE_LIMIT: usize = 220;

pub struct Canvas<'a> {
    /// The screen in interface units.
    pub size: [f32; 2],
    /// Physical pixels per interface unit.
    pub scale: f32,
    pub pointer: Option<[f32; 2]>,
    pub panes: [Vec<Op>; PANES],
    pub hits: Vec<Hit>,
    /// Places that swallow the mouse.
    pub blockers: Vec<Rect>,
    /// Signs and targets on the map, which names are not to be laid over.
    pub keepout: Vec<Rect>,
    cache: &'a mut Cache,
    /// Drawing goes to the upper panes.
    popped: bool,
    /// Ink is being sent to one particular pane.
    only: Option<Pane>,
    tip: Option<(String, bool)>,
}

pub fn rgba(c: Rgb, a: u8) -> [u8; 4] {
    [c[0], c[1], c[2], a]
}

/// How much had been drawn, so that a layout that did not fit can be undone.
pub struct Mark {
    panes: [usize; PANES],
    hits: usize,
    blockers: usize,
}

impl<'a> Canvas<'a> {
    pub fn mark(&self) -> Mark {
        Mark {
            panes: std::array::from_fn(|i| self.panes[i].len()),
            hits: self.hits.len(),
            blockers: self.blockers.len(),
        }
    }

    /// Take back everything drawn since `mark`.
    pub fn rewind(&mut self, mark: &Mark) {
        for (pane, len) in self.panes.iter_mut().zip(mark.panes) {
            pane.truncate(len);
        }
        self.hits.truncate(mark.hits);
        self.blockers.truncate(mark.blockers);
    }

    pub fn new(
        size: [f32; 2],
        scale: f32,
        pointer: Option<[f32; 2]>,
        cache: &'a mut Cache,
    ) -> Self {
        if cache.scale != scale || cache.made.len() > CACHE_LIMIT {
            cache.made.clear();
            cache.scale = scale;
        }
        Self {
            size,
            scale,
            pointer,
            panes: Default::default(),
            hits: Vec::new(),
            blockers: Vec::new(),
            keepout: Vec::new(),
            cache,
            popped: false,
            only: None,
            tip: None,
        }
    }

    /// Draw over everything from now on. Places clicked here win over those
    /// under them.
    pub fn pop(&mut self, popped: bool) {
        self.popped = popped;
    }

    fn base(&mut self) -> &mut Vec<Op> {
        let pane = if self.popped {
            Pane::PopBase
        } else {
            Pane::Base
        };
        &mut self.panes[pane as usize]
    }

    /// Send all ink drawn by `draw` to `pane`.
    pub fn on(&mut self, pane: Pane, draw: impl FnOnce(&mut Self)) {
        let before = self.only.replace(pane);
        draw(self);
        self.only = before;
    }

    /// Darken everything under the upper panes and swallow its clicks.
    pub fn veil(&mut self, alpha: u8) {
        let [w, h] = self.size;
        self.base().push(Op::Poly {
            points: vec![[0., 0.], [w, 0.], [w, h], [0., h]],
            color: [14, 9, 5, alpha],
        });
        self.blockers.push(Rect::new(0., 0., w, h));
        self.hits.clear();
    }

    /// A picture that changes now and then, such as the minimap.
    pub fn picture(&mut self, r: Rect, pixels: Pixels) {
        self.panes[Pane::Chart as usize].push(Op::Image {
            pixels,
            rect: r,
            tint: [255; 4],
        });
    }

    /// A small fixed picture tinted `ink`, printed over whatever is there.
    pub fn stamped(&mut self, pixels: Pixels, rect: Rect, ink: [u8; 4]) {
        self.ink_pane().push(Op::Image {
            pixels,
            rect,
            tint: ink,
        });
    }

    fn ink_pane(&mut self) -> &mut Vec<Op> {
        let pane = self
            .only
            .unwrap_or(if self.popped { Pane::PopInk } else { Pane::Ink });
        &mut self.panes[pane as usize]
    }

    fn texture(&mut self, key: Key, make: impl FnOnce(f32) -> Bitmap) -> (Pixels, [f32; 2]) {
        let s = self.scale;
        self.cache
            .made
            .entry(key)
            .or_insert_with(|| {
                let b = make(s);
                let units = [b.width as f32 / s, b.height as f32 / s];
                (Pixels::new(b.width as u32, b.height as u32, b.data), units)
            })
            .clone()
    }

    /// A texture drawn with a shadow margin around `rect`.
    fn object(&mut self, rect: Rect, key: Key, ink: bool, make: impl FnOnce(f32) -> Bitmap) {
        let (pixels, [w, h]) = self.texture(key, make);
        let op = Op::Image {
            pixels,
            rect: Rect::new(rect.x - MARGIN, rect.y - MARGIN, w, h),
            tint: [255; 4],
        };
        if ink {
            self.ink_pane().push(op);
        } else {
            self.base().push(op);
        }
    }

    pub fn paper(&mut self, r: Rect, sheet: Sheet, edge: Edge, seed: u32) {
        let (w, h) = (r.w.round(), r.h.round());
        let key = Key::Paper(w as u32, h as u32, sheet, edge, seed);
        self.object(r, key, false, |s| {
            materials::paper(w, h, s, sheet, edge, seed)
        });
        self.blockers.push(r);
    }

    pub fn block_of_wood(&mut self, r: Rect, seed: u32) {
        let (w, h) = (r.w.round(), r.h.round());
        let key = Key::Wood(w as u32, h as u32, true, seed);
        self.object(r, key, false, |s| materials::wood(w, h, s, true, seed));
        self.blockers.push(r);
    }

    /// The whole table top, for screens with no map behind them.
    pub fn table(&mut self) {
        // Made in steps so that resizing does not redraw it every frame.
        let w = (self.size[0] / 160.).ceil() * 160.;
        let h = (self.size[1] / 160.).ceil() * 160.;
        let key = Key::Wood(w as u32, h as u32, false, 3);
        // Half resolution is plenty for wood grain.
        let half = (self.scale * 0.5).max(0.5);
        let (pixels, units) = self.texture(key, |_| materials::wood(w, h, half, false, 3));
        let grow = self.scale / half;
        self.base().push(Op::Image {
            pixels,
            rect: Rect::new(0., 0., units[0] * grow, units[1] * grow),
            tint: [255; 4],
        });
    }

    pub fn brass(&mut self, r: Rect, screws: bool, seed: u32) {
        let (w, h) = (r.w.round(), r.h.round());
        let key = Key::Brass(w as u32, h as u32, screws, seed);
        self.object(r, key, false, |s| materials::brass(w, h, s, screws, seed));
        self.blockers.push(r);
    }

    pub fn counter(&mut self, r: Rect, face: Rgb, down: bool, seed: u32) {
        let size = r.w.round();
        let key = Key::Counter(size as u32, face, down, seed);
        self.object(r, key, false, |s| {
            materials::counter(size, s, face, down, seed)
        });
    }

    /// The lever's knob, which moves and so lives with the ink.
    pub fn knob(&mut self, r: Rect) {
        let (w, h) = (r.w.round(), r.h.round());
        let key = Key::Knob(w as u32, h as u32);
        self.object(r, key, true, |s| materials::knob(w, h, s));
    }

    pub fn pin(&mut self, at: [f32; 2]) {
        let (pixels, [w, h]) = self.texture(Key::Pin, materials::pin);
        self.ink_pane().push(Op::Image {
            pixels,
            rect: Rect::new(at[0] - w * 0.5, at[1] - h * 0.5, w, h),
            tint: [255; 4],
        });
    }

    /// A rubber stamp centred on `at`, its capitals about `size` units.
    pub fn stamp(
        &mut self,
        text: &str,
        at: [f32; 2],
        size: f32,
        color: Rgb,
        angle: f32,
        alpha: u8,
    ) {
        let size = size.round().max(9.);
        let turn = (angle * 100.) as i32;
        let key = Key::Stamp(text.to_string(), size as u32, color, turn);
        let scribe = self.cache.scribe.clone();
        let (pixels, [w, h]) = self.texture(key, |s| {
            let span = TextSpan {
                text: text.to_string(),
                font: fonts::font(Face::Stencil),
                font_parameters: fonts::parameters(Face::Stencil, size),
                color: Color::rgb(0, 0, 0),
            };
            let (tw, th) = scribe.as_ref().map_or(
                (fonts::width(text, Face::Stencil, size), size * 1.2),
                |layer| layer.get_text_size(text, &span.font, &span.font_parameters),
            );
            let (w, h) = (tw + size * 0.9, size * 1.65);
            let mut glyphs = Vec::new();
            if let Some(layer) = &scribe {
                let at = (size * 0.45, (h - th) * 0.5);
                // Masks come in physical pixels at the layer's own scale.
                for (byte, _) in text.char_indices() {
                    glyphs.extend(layer.styled_glyph_masks(
                        std::slice::from_ref(&span),
                        at,
                        byte as u32,
                    ));
                }
            }
            let at_scale = scribe.as_ref().map_or(s, Layer::scale_factor);
            materials::stamp(
                &glyphs,
                w,
                h,
                at_scale,
                color,
                turn as f32 / 100.,
                text.len() as u32,
            )
        });
        self.ink_pane().push(Op::Image {
            pixels,
            rect: Rect::new(at[0] - w * 0.5, at[1] - h * 0.5, w, h),
            tint: [255, 255, 255, alpha],
        });
    }

    pub fn hazard(&mut self, r: Rect, alpha: u8) {
        let (w, h) = (r.w.round().max(1.), r.h.round().max(1.));
        let key = Key::Hazard(w as u32, h as u32);
        let (pixels, _) = self.texture(key, |s| materials::hazard(w, h, s));
        self.ink_pane().push(Op::Image {
            pixels,
            rect: r,
            tint: [255, 255, 255, alpha],
        });
    }

    pub fn poly(&mut self, points: &[[f32; 2]], color: [u8; 4]) {
        self.ink_pane().push(Op::Poly {
            points: points.to_vec(),
            color,
        });
    }

    pub fn fill(&mut self, r: Rect, color: [u8; 4]) {
        self.poly(
            &[
                [r.x, r.y],
                [r.x + r.w, r.y],
                [r.x + r.w, r.y + r.h],
                [r.x, r.y + r.h],
            ],
            color,
        );
    }

    /// A ruled box.
    pub fn frame(&mut self, r: Rect, thick: f32, color: [u8; 4]) {
        self.fill(Rect::new(r.x, r.y, r.w, thick), color);
        self.fill(Rect::new(r.x, r.y + r.h - thick, r.w, thick), color);
        self.fill(Rect::new(r.x, r.y + thick, thick, r.h - 2. * thick), color);
        self.fill(
            Rect::new(r.x + r.w - thick, r.y + thick, thick, r.h - 2. * thick),
            color,
        );
    }

    pub fn line(&mut self, a: [f32; 2], b: [f32; 2], width: f32, color: [u8; 4]) {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        if length < 0.01 {
            return;
        }
        let (nx, ny) = (-dy / length * width * 0.5, dx / length * width * 0.5);
        self.poly(
            &[
                [a[0] + nx, a[1] + ny],
                [b[0] + nx, b[1] + ny],
                [b[0] - nx, b[1] - ny],
                [a[0] - nx, a[1] - ny],
            ],
            color,
        );
    }

    pub fn disc(&mut self, at: [f32; 2], radius: f32, color: [u8; 4]) {
        self.ink_pane().push(Op::Disc { at, radius, color });
    }

    /// A wax-pencil ring round something chosen, drawn by hand.
    pub fn circled(&mut self, r: Rect, color: [u8; 4], seed: u32) {
        let c = r.centre();
        let points: Vec<[f32; 2]> = (0..=34)
            .map(|i| {
                let t = i as f32 / 32. * std::f32::consts::TAU - 2.6;
                let wobble = 1. + 0.03 * (t * 2.3 + seed as f32).sin() + 0.05 * (i as f32 / 34.);
                let (sin, cos) = t.sin_cos();
                // Squarer than an ellipse, as a hand would go round a word.
                let ease = |v: f32| v.signum() * v.abs().powf(0.55);
                [
                    c[0] + ease(cos) * r.w * 0.5 * wobble,
                    c[1] + ease(sin) * r.h * 0.5 * wobble,
                ]
            })
            .collect();
        for pair in points.windows(2) {
            self.line(pair[0], pair[1], 2.4, color);
        }
    }

    pub fn text(
        &mut self,
        text: impl Into<String>,
        at: [f32; 2],
        face: Face,
        size: f32,
        color: [u8; 4],
        align: Align,
    ) {
        self.ink_pane().push(Op::Text {
            text: text.into(),
            at,
            // Nothing smaller can be read at a glance on a 1080p screen.
            size: size.max(SMALLEST),
            face,
            color,
            align,
        });
    }

    pub fn typed(&mut self, text: impl Into<String>, at: [f32; 2], size: f32, color: Rgb) {
        self.text(text, at, Face::Typed, size, rgba(color, 255), Align::Left);
    }

    pub fn worn(&mut self, text: impl Into<String>, at: [f32; 2], size: f32, color: Rgb) {
        self.text(text, at, Face::Worn, size, rgba(color, 255), Align::Left);
    }

    pub fn figure(
        &mut self,
        text: impl Into<String>,
        at: [f32; 2],
        size: f32,
        color: Rgb,
        align: Align,
    ) {
        self.text(text, at, Face::Figures, size, rgba(color, 255), align);
    }

    /// Stencil lettering.
    pub fn stencil(&mut self, text: &str, at: [f32; 2], size: f32, color: [u8; 4], align: Align) {
        self.text(text, at, Face::Stencil, size, color, align);
    }

    pub fn hovered(&self, r: Rect) -> bool {
        self.pointer.is_some_and(|p| r.contains(p))
    }

    /// Make `r` clickable. Returns whether the pointer is over it.
    pub fn hit(&mut self, r: Rect, action: Action) -> bool {
        self.place(r, action, None, None)
    }

    /// The same with a note on hover and possibly a reason it is refused.
    pub fn place(
        &mut self,
        r: Rect,
        action: Action,
        note: Option<String>,
        refused: Option<String>,
    ) -> bool {
        let over = self.hovered(r);
        if over {
            if let Some(why) = &refused {
                self.tip = Some((why.clone(), true));
            } else if let Some(note) = note {
                self.tip = Some((note, false));
            }
        }
        self.hits.push(Hit {
            rect: r,
            action,
            refused,
        });
        over
    }

    /// The topmost place under `p`.
    pub fn hit_at(hits: &[Hit], p: [f32; 2]) -> Option<&Hit> {
        hits.iter().rev().find(|h| h.rect.contains(p))
    }

    /// Draw the hover note, last of all.
    pub fn finish(&mut self) {
        let Some((text, warning)) = self.tip.take() else {
            return;
        };
        let Some(p) = self.pointer else { return };
        self.pop(true);
        let lines = wrap(&text, 34);
        let widest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let w = widest as f32 * 7.4 + 22.;
        let h = lines.len() as f32 * 15. + 14.;
        let x = (p[0] + 14.).min(self.size[0] - w - 6.).max(6.);
        // Near the foot of the screen the tag goes above, clear of the prices.
        let y = if p[1] + 40. + h > self.size[1] {
            p[1] - h - 34.
        } else {
            p[1] + 22.
        };
        let r = Rect::new(x, y, w, h);
        // A tag, drawn in ink so that it needs no texture of its own.
        self.fill(Rect::new(x + 3., y + 4., w, h), [10, 6, 2, 120]);
        self.fill(r, rgba(materials::BUFF, 255));
        self.frame(r.inset(2.), 1., rgba(materials::INK, 130));
        let color = if warning {
            materials::RED
        } else {
            materials::INK
        };
        for (i, line) in lines.iter().enumerate() {
            self.typed(
                line.as_str(),
                [x + 11., y + 6. + i as f32 * 15.],
                12.,
                color,
            );
        }
        self.pop(false);
    }

    /// Send one pane to its layer.
    pub fn paint(ops: &[Op], layer: &Layer) {
        let color = |c: [u8; 4]| Color::rgba(c[0], c[1], c[2], c[3]);
        for op in ops {
            match op {
                Op::Image { pixels, rect, tint } => {
                    // Textures sit on whole pixels, or they blur.
                    let s = layer.scale_factor();
                    let snap = |v: f32| (v * s).round() / s;
                    layer.draw_image(
                        pixels.clone(),
                        (snap(rect.x), snap(rect.y)),
                        (rect.w, rect.h),
                        color(*tint),
                    );
                }
                Op::Poly { points, color: c } => {
                    let points: Vec<(f32, f32)> = points.iter().map(|p| (p[0], p[1])).collect();
                    if let [a, b, c2, d] = points[..]
                        && a.1 == b.1
                        && c2.1 == d.1
                        && a.0 == d.0
                        && b.0 == c2.0
                        && b.0 > a.0
                        && d.1 > a.1
                    {
                        layer.draw_rectangle(a, (b.0 - a.0, d.1 - a.1), color(*c), Rounding::NONE);
                    } else {
                        layer.draw_polygon(&points, color(*c));
                    }
                }
                Op::Disc {
                    at,
                    radius,
                    color: c,
                } => layer.draw_circle((at[0], at[1]), *radius, color(*c)),
                Op::Text {
                    text,
                    at,
                    size,
                    face,
                    color: c,
                    align,
                } => {
                    let horizontal = match align {
                        Align::Left => HorizontalAlign::Left,
                        Align::Centre => HorizontalAlign::Center,
                        Align::Right => HorizontalAlign::Right,
                    };
                    layer.draw_text(
                        text,
                        (at[0], at[1]),
                        color(*c),
                        Alignment {
                            horizontal,
                            vertical: VerticalAlign::Top,
                        },
                        fonts::font(*face),
                        fonts::parameters(*face, *size),
                    );
                }
            }
        }
    }
}

/// Break `text` into lines of at most `columns` characters at spaces.
pub fn wrap(text: &str, columns: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("never empty");
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > columns {
            lines.push(word.to_string());
        } else {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
    }
    lines
}
