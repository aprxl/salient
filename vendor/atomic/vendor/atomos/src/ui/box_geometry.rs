//! Box geometry shared by background, border and rounded overflow hits.
use super::{Bounds, Len};
use crate::renderer::{Color, FillRule, Layer, PathPaint, Rounding};
use std::fmt::Write;

pub(super) fn absolute(value: Len) -> f32 {
    let Len::Px(value) = value else {
        panic!("border widths and corner radii require absolute pixel lengths");
    };
    nonnegative(value)
}
fn nonnegative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

pub(super) fn corners(mut rounding: Rounding, mask: u8, value: f32) -> Rounding {
    let values = [
        &mut rounding.top_left,
        &mut rounding.top_right,
        &mut rounding.bottom_right,
        &mut rounding.bottom_left,
    ];
    for (index, corner) in values.into_iter().enumerate() {
        if mask & (1 << index) != 0 {
            *corner = nonnegative(value);
        }
    }
    rounding
}
pub(super) fn clamped(rounding: Rounding, bounds: Bounds) -> Rounding {
    // GPUI clamps each corner to half the shorter side before painting. This
    // also keeps lyon from applying a different oversized-radius adjustment.
    let limit = (bounds.width.min(bounds.height) * 0.5).max(0.0);
    Rounding {
        top_left: nonnegative(rounding.top_left).min(limit),
        top_right: nonnegative(rounding.top_right).min(limit),
        bottom_right: nonnegative(rounding.bottom_right).min(limit),
        bottom_left: nonnegative(rounding.bottom_left).min(limit),
    }
}
pub(super) fn spread(rounding: Rounding, amount: f32) -> Rounding {
    Rounding {
        top_left: rounding.top_left + amount,
        top_right: rounding.top_right + amount,
        bottom_right: rounding.bottom_right + amount,
        bottom_left: rounding.bottom_left + amount,
    }
}
pub(super) fn contains(bounds: Bounds, rounding: Rounding, point: (f32, f32)) -> bool {
    if !bounds.contains(point) {
        return false;
    }
    let r = clamped(rounding, bounds);
    for (radius, cx, cy, x_side, y_side) in [
        (
            r.top_left,
            bounds.x + r.top_left,
            bounds.y + r.top_left,
            -1.0,
            -1.0,
        ),
        (
            r.top_right,
            bounds.right() - r.top_right,
            bounds.y + r.top_right,
            1.0,
            -1.0,
        ),
        (
            r.bottom_right,
            bounds.right() - r.bottom_right,
            bounds.bottom() - r.bottom_right,
            1.0,
            1.0,
        ),
        (
            r.bottom_left,
            bounds.x + r.bottom_left,
            bounds.bottom() - r.bottom_left,
            -1.0,
            1.0,
        ),
    ] {
        let dx = point.0 - cx;
        let dy = point.1 - cy;
        if radius > 0.0
            && dx * x_side > 0.0
            && dy * y_side > 0.0
            && dx * dx + dy * dy > radius * radius
        {
            return false;
        }
    }
    true
}

#[derive(Clone, Copy)]
struct Radii {
    x: [f32; 4],
    y: [f32; 4],
}
impl Radii {
    fn outer(r: Rounding) -> Self {
        let values = [r.top_left, r.top_right, r.bottom_right, r.bottom_left];
        Self {
            x: values,
            y: values,
        }
    }
    fn inset(mut self, widths: [f32; 4], bounds: Bounds) -> Self {
        let [top, right, bottom, left] = widths;
        for (index, (horizontal, vertical)) in
            [(left, top), (right, top), (right, bottom), (left, bottom)]
                .into_iter()
                .enumerate()
        {
            self.x[index] = (self.x[index] - horizontal).max(0.0);
            self.y[index] = (self.y[index] - vertical).max(0.0);
        }
        // Very thick asymmetric edges can leave a smaller hole than its radii.
        let mut factor = 1.0_f32;
        for (available, needed) in [
            (bounds.width, self.x[0] + self.x[1]),
            (bounds.width, self.x[3] + self.x[2]),
            (bounds.height, self.y[0] + self.y[3]),
            (bounds.height, self.y[1] + self.y[2]),
        ] {
            if needed > 0.0 {
                factor = factor.min(available / needed);
            }
        }
        for radius in self.x.iter_mut().chain(self.y.iter_mut()) {
            *radius *= factor;
        }
        self
    }
}
fn append_path(path: &mut String, r: Bounds, c: Radii) {
    // Same cubic approximation used by lyon's rounded-rectangle builder.
    // Inner corners may be elliptical when horizontal/vertical borders differ.
    const K: f32 = 0.55191505;
    let [tlx, trx, brx, blx] = c.x;
    let [tly, try_, bry, bly] = c.y;
    let (x, y, right, bottom) = (r.x, r.y, r.right(), r.bottom());
    write!(path,"M {} {y} H {} C {} {y} {right} {} {right} {} V {} C {right} {} {} {bottom} {} {bottom} H {} C {} {bottom} {x} {} {x} {} V {} C {x} {} {} {y} {} {y} Z",
        x+tlx,right-trx,right-trx+K*trx,y+try_-K*try_,y+try_,
        bottom-bry,bottom-bry+K*bry,right-brx+K*brx,right-brx,
        x+blx,x+blx-K*blx,bottom-bly+K*bly,bottom-bly,
        y+tly,y+tly-K*tly,x+tlx-K*tlx,x+tlx).expect("writing a box path");
}
pub(super) fn border(rect: Bounds, inner: Bounds, rounding: Rounding, color: Color, layer: &Layer) {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let widths = [
        (inner.y - rect.y).max(0.0),
        (rect.right() - inner.right()).max(0.0),
        (rect.bottom() - inner.bottom()).max(0.0),
        (inner.x - rect.x).max(0.0),
    ];
    if widths.iter().all(|width| *width == 0.0) {
        return;
    }
    if !rounding.is_none() {
        let radii = Radii::outer(rounding);
        let mut path = String::with_capacity(768);
        append_path(&mut path, rect, radii);
        if inner.width > 0.0 && inner.height > 0.0 {
            path.push(' ');
            append_path(&mut path, inner, radii.inset(widths, inner));
        }
        layer
            .draw_path(
                &path,
                (0.0, 0.0),
                PathPaint::Fill {
                    color,
                    rule: FillRule::EvenOdd,
                },
            )
            .expect("border ring path");
    } else {
        // Disjoint strips: translucent borders blend once, including oversized
        // opposite edges and corners. All edges are solved/snapped coordinates.
        let strips = [
            Bounds::new(rect.x, rect.y, rect.width, widths[0]),
            Bounds::new(rect.x, inner.bottom(), rect.width, widths[2]),
            Bounds::new(rect.x, inner.y, widths[3], inner.height),
            Bounds::new(inner.right(), inner.y, widths[1], inner.height),
        ];
        for strip in strips {
            if strip.width > 0.0 && strip.height > 0.0 {
                layer.draw_rectangle(
                    strip.position(),
                    strip.size(),
                    color.clone(),
                    Rounding::NONE,
                );
            }
        }
    }
}
