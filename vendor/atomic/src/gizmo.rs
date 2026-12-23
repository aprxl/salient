use atomic::{
    camera::{Camera, FOV_Y},
    math::{AXES, add, cross, dot, mul, sub},
    scene::{Object, Vec3},
};
use atomos::renderer::{Color, Layer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum Tool {
    #[default]
    Move,
    Rotate,
    Scale,
}

type Point = (f32, f32);
const LENGTH: f32 = 102.;
const RADIUS: f32 = 79.;
const SEGMENTS: usize = 64;
const CENTER: usize = 3;

fn delta(p: Point, q: Point) -> Point {
    (p.0 - q.0, p.1 - q.1)
}
fn length(a: Point) -> f32 {
    a.0.hypot(a.1)
}
fn inner(a: Point, b: Point) -> f32 {
    a.0 * b.0 + a.1 * b.1
}
fn det(a: Point, b: Point) -> f32 {
    a.0 * b.1 - a.1 * b.0
}
fn along(p: Point, d: Point, s: f32) -> Point {
    (p.0 + d.0 * s, p.1 + d.1 * s)
}
fn unit(v: Point) -> Point {
    let n = length(v).max(0.001);
    (v.0 / n, v.1 / n)
}
fn distance(p: Point, a: Point, b: Point) -> f32 {
    let v = delta(b, a);
    let t = (inner(delta(p, a), v) / inner(v, v).max(1e-6)).clamp(0., 1.);
    length(delta(p, along(a, v, t)))
}

#[derive(Clone, Copy)]
pub struct Gizmo {
    tool: Tool,
    center: Point,
    vectors: [Point; 3],
    scale: f32,
    radius: f32,
    right: Vec3,
    up: Vec3,
}

impl Gizmo {
    pub fn new(tool: Tool, obj: &Object, camera: Camera, area: [f32; 4]) -> Option<Self> {
        let p = obj.pose().0;
        let [x, y] = camera.project(p, area)?;
        let [left, top, w, h] = area;
        if x < left || x > left + w || y < top || y > top + h {
            return None;
        }
        let (right, forward) = camera.basis();
        let up = cross(right, forward);
        let focal = h * 0.5 / (FOV_Y * 0.5).tan();
        let depth = dot(sub(p, camera.position), forward);
        let scale = focal / depth;
        let axes = if tool == Tool::Move {
            AXES
        } else {
            obj.orientation().0
        };
        // Project the local tangent at the pivot, keeping the handles readable at any depth.
        let vectors = axes.map(|a| {
            let dz = dot(a, forward) / focal;
            (
                dot(a, right) - (x - left - w / 2.) * dz,
                -dot(a, up) - (y - top - h / 2.) * dz,
            )
        });
        Some(Self {
            tool,
            center: (x, y),
            vectors,
            scale,
            radius: (w * 0.13).min(RADIUS),
            right,
            up,
        })
    }
    fn axis(self, i: usize) -> Point {
        let v = self.vectors[i];
        if length(v) < 0.035 {
            return [(-0.74, 0.67), (0.70, -0.71), (-0.66, 0.75)][i];
        }
        unit(v)
    }
    fn tip(self, i: usize) -> Point {
        along(
            self.center,
            self.axis(i),
            LENGTH * length(self.vectors[i]).clamp(0.55, 1.),
        )
    }
    fn ring(self, i: usize, angle: f32) -> Point {
        let (s, c) = angle.sin_cos();
        along(
            along(self.center, self.vectors[(i + 1) % 3], self.radius * c),
            self.vectors[(i + 2) % 3],
            self.radius * s,
        )
    }
    fn segments(self, i: usize) -> impl Iterator<Item = (Point, Point)> {
        (0..SEGMENTS).map(move |k| {
            let dt = std::f32::consts::TAU / SEGMENTS as f32;
            (
                self.ring(i, k as f32 * dt),
                self.ring(i, (k + 1) as f32 * dt),
            )
        })
    }
    fn hit(self, p: Point) -> Option<usize> {
        if self.tool != Tool::Rotate && length(delta(p, self.center)) <= 9. {
            return Some(CENTER);
        }
        let mut best = 8.5;
        let mut index = None;
        for i in 0..3 {
            let d = if self.tool == Tool::Rotate {
                self.segments(i)
                    .map(|(a, b)| distance(p, a, b))
                    .fold(f32::INFINITY, f32::min)
            } else {
                distance(p, self.center, self.tip(i))
            };
            if d < best {
                index = Some(i);
                best = d;
            }
        }
        index
    }

    pub fn grab(self, mouse: Point, original: &Object) -> Option<Drag> {
        let axis = self.hit(mouse)?;
        Some(Drag {
            gizmo: self,
            axis,
            start: mouse,
            original: original.clone(),
            preview: original.clone(),
        })
    }

    pub fn draw(self, layer: &Layer, mouse: Point, drag: Option<&Drag>) {
        let highlight = drag.map(|d| d.axis).or_else(|| self.hit(mouse));
        let dark = Color::rgb(21, 24, 29);
        let amber = Color::rgb(255, 189, 98);
        let colors = [
            Color::rgb(255, 104, 108),
            Color::rgb(101, 228, 157),
            Color::rgb(102, 173, 255),
        ];
        for (i, color) in colors.into_iter().enumerate() {
            let color = if highlight == Some(i) {
                amber.clone()
            } else {
                color
            };
            if self.tool == Tool::Rotate {
                for (width, ink) in [(5., dark.clone()), (2.5, color)] {
                    for (a, b) in self.segments(i) {
                        line(layer, a, b, width, ink.clone());
                    }
                }
            } else {
                let b = self.tip(i);
                let dir = self.axis(i);
                let side = (-dir.1, dir.0);
                line(layer, self.center, b, 6., dark.clone());
                line(layer, self.center, b, 3., color.clone());
                for (pad, ink) in [(1.6, dark.clone()), (0., color)] {
                    if self.tool == Tool::Move {
                        let base = along(b, dir, -12. - pad);
                        layer.draw_polygon(
                            &[
                                along(b, dir, 6. + pad),
                                along(base, side, 6. + pad),
                                along(base, side, -6. - pad),
                            ],
                            ink,
                        );
                    } else {
                        square(layer, b, 6. + pad, ink);
                    }
                }
            }
        }
        if self.tool != Tool::Rotate {
            square(layer, self.center, 7., dark);
            square(
                layer,
                self.center,
                5.,
                if highlight == Some(CENTER) {
                    amber
                } else {
                    Color::rgb(246, 246, 244)
                },
            );
        }
    }
}

fn line(l: &Layer, a: Point, b: Point, width: f32, color: Color) {
    let d = unit(delta(b, a));
    let side = (-d.1, d.0);
    let w = width / 2.;
    let (a, b) = (along(a, d, -0.45), along(b, d, 0.45));
    l.draw_polygon(
        &[
            along(a, side, w),
            along(b, side, w),
            along(b, side, -w),
            along(a, side, -w),
        ],
        color,
    );
}
fn square(l: &Layer, p: Point, r: f32, color: Color) {
    l.draw_rectangle(
        (p.0 - r, p.1 - r),
        (2. * r, 2. * r),
        color,
        atomos::renderer::Rounding::uniform(1.),
    );
}

pub struct Drag {
    gizmo: Gizmo,
    axis: usize,
    start: Point,
    original: Object,
    pub preview: Object,
}

impl Drag {
    pub fn update(&mut self, mouse: Point) {
        let g = self.gizmo;
        let i = self.axis;
        let d = delta(mouse, self.start);
        let mut obj = self.original.clone();
        let pivot = obj.pose().0;
        if length(d) < 1. {
            self.preview = obj;
            return;
        }
        match g.tool {
            Tool::Move => {
                let offset = if i == CENTER {
                    sub(mul(g.right, d.0 / g.scale), mul(g.up, d.1 / g.scale))
                } else {
                    let amount = inner(d, g.axis(i)) / (length(g.vectors[i]).max(0.15) * g.scale);
                    mul(AXES[i], amount)
                };
                obj.position = add(obj.position, offset);
            }
            Tool::Scale => {
                if i == CENTER {
                    let factor = ((d.0 - d.1) * 0.008).exp();
                    obj.size = obj.size.map(|v| (v * factor).clamp(0.01, 1000.));
                } else {
                    let pixels = inner(d, g.axis(i));
                    obj.size[i] = (obj.size[i]
                        + pixels * 2. / (length(g.vectors[i]).max(0.3) * g.scale))
                        .clamp(0.01, 1000.);
                }
            }
            Tool::Rotate => {
                let u = g.vectors[(i + 1) % 3];
                let v = g.vectors[(i + 2) % 3];
                let normal = det(u, v);
                let angle = if normal.abs() > 0.14 {
                    let local = |p| {
                        let a = delta(p, g.center);
                        (det(a, v), det(u, a))
                    };
                    let a = local(self.start);
                    let b = local(mouse);
                    det(a, b).atan2(inner(a, b))
                } else {
                    // Edge-on rings have no reliable polar angle.
                    let (a, b) = g
                        .segments(i)
                        .min_by(|(a, b), (c, d)| {
                            distance(self.start, *a, *b).total_cmp(&distance(self.start, *c, *d))
                        })
                        .unwrap();
                    inner(d, unit(delta(b, a))) / g.radius
                };
                obj.rotation = obj.orientation().rotate_local(i, angle);
            }
        }
        if g.tool != Tool::Move && obj.open {
            obj.position = add(obj.position, sub(pivot, obj.pose().0));
        }
        if obj.validate().is_ok() {
            self.preview = obj;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use atomic::document::Document;

    #[test]
    fn drag_all_axes_and_preserve_local_orientation() {
        let doc = Document::load(&crate::map_path(0)).unwrap();
        let obj = &doc.scene().objects[0];
        let make =
            |tool| Gizmo::new(tool, obj, doc.scene().camera, [226., 52., 856., 718.]).unwrap();
        for i in 0..3 {
            for mode in [Tool::Scale, Tool::Move] {
                let g = make(mode);
                let mut drag = g.grab(g.tip(i), obj).unwrap();
                assert_eq!(drag.axis, i);
                drag.update(along(g.tip(i), g.axis(i), 40.));
                let (old, new) = if mode == Tool::Scale {
                    (obj.size, drag.preview.size)
                } else {
                    (obj.position, drag.preview.position)
                };
                assert!(new[i] > old[i]);
                assert_eq!(new[(i + 1) % 3], old[(i + 1) % 3]);
                assert_eq!(new[(i + 2) % 3], old[(i + 2) % 3]);
            }
            let g = make(Tool::Rotate);
            let angle = 0.73;
            let mut drag = g.grab(g.ring(i, angle), obj).unwrap();
            assert_eq!(drag.axis, i);
            drag.update(g.ring(i, angle + 0.6));
            let axes = drag.preview.orientation().0;
            assert!((dot(axes[i], AXES[i]) - 1.).abs() < 0.0001);
            let j = (i + 1) % 3;
            assert!((dot(axes[j], AXES[j]) - 0.6_f32.cos()).abs() < 0.001);
        }
    }
}
