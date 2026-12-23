//! Small tactile materials for the Japanese desktop-utility direction. They are
//! ordinary colors/elements, so themes and event states can replace every part.
use super::{Div, ParentElement, Styled, div};
use crate::renderer::{Color, GradientDirection};

pub fn enamel(base: Color) -> Color {
    match base {
        Color::Solid(bottom) => {
            let mut top = bottom;
            for channel in &mut top[..3] {
                *channel = (*channel as f32 + (255.0 - *channel as f32) * 0.20).round() as u8;
            }
            Color::gradient(top, bottom, GradientDirection::Vertical)
        }
        other => other,
    }
}

pub fn raised<'a>(width: f32, height: f32, base: Color, edge: Color, hairline: f32) -> Div<'a> {
    div()
        .w(width)
        .h(height)
        .flex_shrink_0()
        .bg(enamel(base))
        .border(hairline)
        .border_color(edge)
        .rounded(2.0)
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top(0.0)
                .left(0.0)
                .w_full()
                .h(hairline)
                .bg(Color::rgba(255, 255, 255, 110)),
        )
        .child(
            div()
                .absolute()
                .bottom(0.0)
                .left(0.0)
                .w_full()
                .h(hairline)
                .bg(Color::rgba(0, 0, 0, 35)),
        )
}
