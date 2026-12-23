//! Chainable GPUI utility names. Spacing units are quarter rem (4 logical px at
//! the default 16px rem), while `px` and percentages stay explicit lengths.
use super::{Appearance, Div, Len};
use crate::{
    layout::{Align, Justify, Overflow, Style},
    renderer::Color,
};

macro_rules! box_methods {
    ($property:ident; $( $method:ident, $mask:expr => [$($alias:ident : $value:expr),*]; )*) => {
        $(fn $method(self,value:impl Into<Len>)->Self {
            self.styled(StyleProperty::$property($mask,super::box_geometry::absolute(value.into())))
        }
        $(fn $alias(self)->Self { self.$method($value) })*)*
    };
}

pub trait Styled: Sized {
    #[doc(hidden)]
    fn styled(self, property: StyleProperty) -> Self;
    fn flex(self) -> Self {
        self.styled(StyleProperty::Flex)
    }
    fn block(self) -> Self {
        self.styled(StyleProperty::Block)
    }
    fn hidden(self) -> Self {
        self.styled(StyleProperty::Hidden)
    }
    fn invisible(self) -> Self {
        self.styled(StyleProperty::Visibility(false))
    }
    fn visible(self) -> Self {
        self.styled(StyleProperty::Visibility(true))
    }
    fn grid(self) -> Self {
        self.styled(StyleProperty::Grid)
    }
    fn grid_cols(self, count: usize) -> Self {
        self.styled(StyleProperty::GridColumns(count))
    }
    fn grid_rows(self, count: usize) -> Self {
        self.styled(StyleProperty::GridRows(count))
    }
    fn grid_cols_1(self) -> Self {
        self.grid_cols(1)
    }
    fn grid_cols_2(self) -> Self {
        self.grid_cols(2)
    }
    fn grid_cols_3(self) -> Self {
        self.grid_cols(3)
    }
    fn grid_cols_4(self) -> Self {
        self.grid_cols(4)
    }
    fn col_span(self, count: u16) -> Self {
        self.styled(StyleProperty::ColumnSpan(count))
    }
    fn row_span(self, count: u16) -> Self {
        self.styled(StyleProperty::RowSpan(count))
    }
    fn col_start(self, index: i16) -> Self {
        self.styled(StyleProperty::ColumnStart(index))
    }
    fn row_start(self, index: i16) -> Self {
        self.styled(StyleProperty::RowStart(index))
    }
    fn flex_col(self) -> Self {
        self.styled(StyleProperty::Column)
    }
    fn flex_row(self) -> Self {
        self.styled(StyleProperty::Row)
    }
    fn flex_row_reverse(self) -> Self {
        self.styled(StyleProperty::RowReverse)
    }
    fn flex_col_reverse(self) -> Self {
        self.styled(StyleProperty::ColumnReverse)
    }
    fn flex_1(self) -> Self {
        self.styled(StyleProperty::FlexOne)
    }
    fn flex_auto(self) -> Self {
        self.styled(StyleProperty::FlexAuto)
    }
    fn flex_initial(self) -> Self {
        self.styled(StyleProperty::FlexInitial)
    }
    fn flex_none(self) -> Self {
        self.styled(StyleProperty::FlexNone)
    }
    fn flex_basis(self, basis: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Basis(basis.into()))
    }
    fn flex_grow(self, weight: f32) -> Self {
        self.styled(StyleProperty::Grow(weight))
    }
    fn flex_grow_0(self) -> Self {
        self.flex_grow(0.0)
    }
    fn flex_grow_1(self) -> Self {
        self.flex_grow(1.0)
    }
    fn flex_shrink(self, weight: f32) -> Self {
        self.styled(StyleProperty::Shrink(weight))
    }
    fn flex_shrink_0(self) -> Self {
        self.flex_shrink(0.0)
    }
    fn flex_shrink_1(self) -> Self {
        self.flex_shrink(1.0)
    }
    fn flex_wrap(self) -> Self {
        self.styled(StyleProperty::Wrap)
    }
    fn flex_wrap_reverse(self) -> Self {
        self.styled(StyleProperty::WrapReverse)
    }
    fn flex_nowrap(self) -> Self {
        self.styled(StyleProperty::NoWrap)
    }
    fn content_normal(self) -> Self {
        self.styled(StyleProperty::NormalContent)
    }
    fn content_start(self) -> Self {
        self.styled(StyleProperty::AlignContent(Justify::Start))
    }
    fn content_end(self) -> Self {
        self.styled(StyleProperty::AlignContent(Justify::End))
    }
    fn content_center(self) -> Self {
        self.styled(StyleProperty::AlignContent(Justify::Center))
    }
    fn content_between(self) -> Self {
        self.styled(StyleProperty::AlignContent(Justify::SpaceBetween))
    }
    fn content_around(self) -> Self {
        self.styled(StyleProperty::AlignContent(Justify::SpaceAround))
    }
    fn content_evenly(self) -> Self {
        self.styled(StyleProperty::AlignContent(Justify::SpaceEvenly))
    }
    fn content_stretch(self) -> Self {
        self.styled(StyleProperty::StretchContent)
    }
    fn w(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Width(value.into()))
    }
    fn h(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Height(value.into()))
    }
    fn size(self, value: impl Into<Len>) -> Self {
        let v = value.into();
        self.w(v).h(v)
    }
    fn w_full(self) -> Self {
        self.w(Len::Pct(1.0))
    }
    fn h_full(self) -> Self {
        self.h(Len::Pct(1.0))
    }
    fn size_full(self) -> Self {
        self.w_full().h_full()
    }
    fn size_8(self) -> Self {
        self.size(32.0)
    }
    fn min_w(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MinWidth(value.into()))
    }
    fn min_h(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MinHeight(value.into()))
    }
    fn max_w(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MaxWidth(value.into()))
    }
    fn max_h(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MaxHeight(value.into()))
    }
    fn gap(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Gap(value.into()))
    }
    fn gap_x(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::GapX(value.into()))
    }
    fn gap_y(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::GapY(value.into()))
    }
    fn gap_1(self) -> Self {
        self.gap(4.0)
    }
    fn gap_2(self) -> Self {
        self.gap(8.0)
    }
    fn gap_3(self) -> Self {
        self.gap(12.0)
    }
    fn gap_4(self) -> Self {
        self.gap(16.0)
    }
    fn p(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Padding(value.into()))
    }
    fn px(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::PaddingX(value.into()))
    }
    fn py(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::PaddingY(value.into()))
    }
    fn pt(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::PaddingTop(value.into()))
    }
    fn pr(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::PaddingRight(value.into()))
    }
    fn pb(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::PaddingBottom(value.into()))
    }
    fn pl(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::PaddingLeft(value.into()))
    }
    fn p_1(self) -> Self {
        self.p(4.0)
    }
    fn p_2(self) -> Self {
        self.p(8.0)
    }
    fn p_3(self) -> Self {
        self.p(12.0)
    }
    fn p_4(self) -> Self {
        self.p(16.0)
    }
    fn m(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Margin(value.into()))
    }
    fn mx(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MarginX(value.into()))
    }
    fn my(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MarginY(value.into()))
    }
    fn mt(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MarginTop(value.into()))
    }
    fn mr(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MarginRight(value.into()))
    }
    fn mb(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MarginBottom(value.into()))
    }
    fn ml(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::MarginLeft(value.into()))
    }
    fn absolute(self) -> Self {
        self.styled(StyleProperty::Absolute)
    }
    fn relative(self) -> Self {
        self.styled(StyleProperty::Relative)
    }
    fn top(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Top(value.into()))
    }
    fn left(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Left(value.into()))
    }
    fn right(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Right(value.into()))
    }
    fn bottom(self, value: impl Into<Len>) -> Self {
        self.styled(StyleProperty::Bottom(value.into()))
    }
    fn inset_0(self) -> Self {
        self.styled(StyleProperty::InsetZero)
    }
    fn justify_center(self) -> Self {
        self.styled(StyleProperty::Justify(Justify::Center))
    }
    fn justify_between(self) -> Self {
        self.styled(StyleProperty::Justify(Justify::SpaceBetween))
    }
    fn justify_end(self) -> Self {
        self.styled(StyleProperty::Justify(Justify::End))
    }
    fn justify_start(self) -> Self {
        self.styled(StyleProperty::Justify(Justify::Start))
    }
    fn justify_around(self) -> Self {
        self.styled(StyleProperty::Justify(Justify::SpaceAround))
    }
    fn justify_evenly(self) -> Self {
        self.styled(StyleProperty::Justify(Justify::SpaceEvenly))
    }
    fn items_stretch(self) -> Self {
        self.styled(StyleProperty::AlignItems(Align::Stretch))
    }
    fn items_baseline(self) -> Self {
        self.styled(StyleProperty::AlignItems(Align::Baseline))
    }
    fn self_start(self) -> Self {
        self.styled(StyleProperty::AlignSelf(Align::Start))
    }
    fn self_end(self) -> Self {
        self.styled(StyleProperty::AlignSelf(Align::End))
    }
    fn self_flex_start(self) -> Self {
        self.styled(StyleProperty::AlignSelfFlexStart)
    }
    fn self_flex_end(self) -> Self {
        self.styled(StyleProperty::AlignSelfFlexEnd)
    }
    fn self_auto(self) -> Self {
        self.styled(StyleProperty::AlignSelfAuto)
    }
    fn self_baseline(self) -> Self {
        self.styled(StyleProperty::AlignSelf(Align::Baseline))
    }
    fn self_center(self) -> Self {
        self.styled(StyleProperty::AlignSelf(Align::Center))
    }
    fn self_stretch(self) -> Self {
        self.styled(StyleProperty::AlignSelf(Align::Stretch))
    }
    fn items_center(self) -> Self {
        self.styled(StyleProperty::AlignItems(Align::Center))
    }
    fn items_start(self) -> Self {
        self.styled(StyleProperty::AlignItems(Align::Start))
    }
    fn items_end(self) -> Self {
        self.styled(StyleProperty::AlignItems(Align::End))
    }
    fn overflow_hidden(self) -> Self {
        self.styled(StyleProperty::Clip(true))
    }
    fn overflow_visible(self) -> Self {
        self.styled(StyleProperty::Clip(false))
    }
    fn whitespace_nowrap(self) -> Self {
        self.styled(StyleProperty::TextWrap(false))
    }
    fn whitespace_normal(self) -> Self {
        self.styled(StyleProperty::TextWrap(true))
    }
    fn bg(self, color: Color) -> Self {
        self.styled(StyleProperty::Background(color))
    }
    fn text_color(self, color: Color) -> Self {
        self.styled(StyleProperty::TextColor(color))
    }
    fn text_size(self, size: f32) -> Self {
        self.styled(StyleProperty::TextSize(size))
    }
    fn text_xl(self) -> Self {
        self.text_size(20.0)
    }
    fn font_bold(self) -> Self {
        self.styled(StyleProperty::Bold(true))
    }
    fn opacity(self, value: f32) -> Self {
        self.styled(StyleProperty::Opacity(value.clamp(0.0, 1.0)))
    }
    box_methods!(BorderSides;
        border, 15 => [border_0: 0.0, border_1: 1.0, border_2: 2.0, border_3: 3.0, border_4: 4.0, border_5: 5.0, border_6: 6.0, border_7: 7.0, border_8: 8.0, border_9: 9.0, border_10: 10.0, border_11: 11.0, border_12: 12.0, border_16: 16.0, border_20: 20.0, border_24: 24.0, border_32: 32.0];
        border_t, 1 => [border_t_0: 0.0, border_t_1: 1.0, border_t_2: 2.0, border_t_3: 3.0, border_t_4: 4.0, border_t_5: 5.0, border_t_6: 6.0, border_t_7: 7.0, border_t_8: 8.0, border_t_9: 9.0, border_t_10: 10.0, border_t_11: 11.0, border_t_12: 12.0, border_t_16: 16.0, border_t_20: 20.0, border_t_24: 24.0, border_t_32: 32.0];
        border_r, 2 => [border_r_0: 0.0, border_r_1: 1.0, border_r_2: 2.0, border_r_3: 3.0, border_r_4: 4.0, border_r_5: 5.0, border_r_6: 6.0, border_r_7: 7.0, border_r_8: 8.0, border_r_9: 9.0, border_r_10: 10.0, border_r_11: 11.0, border_r_12: 12.0, border_r_16: 16.0, border_r_20: 20.0, border_r_24: 24.0, border_r_32: 32.0];
        border_b, 4 => [border_b_0: 0.0, border_b_1: 1.0, border_b_2: 2.0, border_b_3: 3.0, border_b_4: 4.0, border_b_5: 5.0, border_b_6: 6.0, border_b_7: 7.0, border_b_8: 8.0, border_b_9: 9.0, border_b_10: 10.0, border_b_11: 11.0, border_b_12: 12.0, border_b_16: 16.0, border_b_20: 20.0, border_b_24: 24.0, border_b_32: 32.0];
        border_l, 8 => [border_l_0: 0.0, border_l_1: 1.0, border_l_2: 2.0, border_l_3: 3.0, border_l_4: 4.0, border_l_5: 5.0, border_l_6: 6.0, border_l_7: 7.0, border_l_8: 8.0, border_l_9: 9.0, border_l_10: 10.0, border_l_11: 11.0, border_l_12: 12.0, border_l_16: 16.0, border_l_20: 20.0, border_l_24: 24.0, border_l_32: 32.0];
        border_x, 10 => [border_x_0: 0.0, border_x_1: 1.0, border_x_2: 2.0, border_x_3: 3.0, border_x_4: 4.0, border_x_5: 5.0, border_x_6: 6.0, border_x_7: 7.0, border_x_8: 8.0, border_x_9: 9.0, border_x_10: 10.0, border_x_11: 11.0, border_x_12: 12.0, border_x_16: 16.0, border_x_20: 20.0, border_x_24: 24.0, border_x_32: 32.0];
        border_y, 5 => [border_y_0: 0.0, border_y_1: 1.0, border_y_2: 2.0, border_y_3: 3.0, border_y_4: 4.0, border_y_5: 5.0, border_y_6: 6.0, border_y_7: 7.0, border_y_8: 8.0, border_y_9: 9.0, border_y_10: 10.0, border_y_11: 11.0, border_y_12: 12.0, border_y_16: 16.0, border_y_20: 20.0, border_y_24: 24.0, border_y_32: 32.0];
    );
    box_methods!(Corners;
        rounded, 15 => [rounded_none: 0.0, rounded_xs: 2.0, rounded_sm: 4.0, rounded_md: 6.0, rounded_lg: 8.0, rounded_xl: 12.0, rounded_2xl: 16.0, rounded_3xl: 24.0, rounded_full: 9999.0];
        rounded_t, 3 => [rounded_t_none: 0.0, rounded_t_xs: 2.0, rounded_t_sm: 4.0, rounded_t_md: 6.0, rounded_t_lg: 8.0, rounded_t_xl: 12.0, rounded_t_2xl: 16.0, rounded_t_3xl: 24.0, rounded_t_full: 9999.0];
        rounded_r, 6 => [rounded_r_none: 0.0, rounded_r_xs: 2.0, rounded_r_sm: 4.0, rounded_r_md: 6.0, rounded_r_lg: 8.0, rounded_r_xl: 12.0, rounded_r_2xl: 16.0, rounded_r_3xl: 24.0, rounded_r_full: 9999.0];
        rounded_b, 12 => [rounded_b_none: 0.0, rounded_b_xs: 2.0, rounded_b_sm: 4.0, rounded_b_md: 6.0, rounded_b_lg: 8.0, rounded_b_xl: 12.0, rounded_b_2xl: 16.0, rounded_b_3xl: 24.0, rounded_b_full: 9999.0];
        rounded_l, 9 => [rounded_l_none: 0.0, rounded_l_xs: 2.0, rounded_l_sm: 4.0, rounded_l_md: 6.0, rounded_l_lg: 8.0, rounded_l_xl: 12.0, rounded_l_2xl: 16.0, rounded_l_3xl: 24.0, rounded_l_full: 9999.0];
        rounded_tl, 1 => [rounded_tl_none: 0.0, rounded_tl_xs: 2.0, rounded_tl_sm: 4.0, rounded_tl_md: 6.0, rounded_tl_lg: 8.0, rounded_tl_xl: 12.0, rounded_tl_2xl: 16.0, rounded_tl_3xl: 24.0, rounded_tl_full: 9999.0];
        rounded_tr, 2 => [rounded_tr_none: 0.0, rounded_tr_xs: 2.0, rounded_tr_sm: 4.0, rounded_tr_md: 6.0, rounded_tr_lg: 8.0, rounded_tr_xl: 12.0, rounded_tr_2xl: 16.0, rounded_tr_3xl: 24.0, rounded_tr_full: 9999.0];
        rounded_br, 4 => [rounded_br_none: 0.0, rounded_br_xs: 2.0, rounded_br_sm: 4.0, rounded_br_md: 6.0, rounded_br_lg: 8.0, rounded_br_xl: 12.0, rounded_br_2xl: 16.0, rounded_br_3xl: 24.0, rounded_br_full: 9999.0];
        rounded_bl, 8 => [rounded_bl_none: 0.0, rounded_bl_xs: 2.0, rounded_bl_sm: 4.0, rounded_bl_md: 6.0, rounded_bl_lg: 8.0, rounded_bl_xl: 12.0, rounded_bl_2xl: 16.0, rounded_bl_3xl: 24.0, rounded_bl_full: 9999.0];
    );
    fn border_color(self, color: Color) -> Self {
        self.styled(StyleProperty::BorderColor(color))
    }
    fn font_normal(self) -> Self {
        self.styled(StyleProperty::Bold(false))
    }
    fn shadow_none(self) -> Self {
        self.styled(StyleProperty::Shadow(0.0))
    }
    fn shadow_lg(self) -> Self {
        self.styled(StyleProperty::Shadow(15.0))
    }
}

impl Styled for Div<'_> {
    #[inline]
    fn styled(mut self, property: StyleProperty) -> Self {
        self.style = property.apply(self.style, &mut self.look);
        self
    }
}

/// A sparse set of setters, evaluated once when its declaration is built.
/// Explicit values such as p(0), opacity(1), and visible() are retained; omitted
/// properties inherit the base style rather than a fresh div's defaults.
#[derive(Clone, Debug, Default)]
pub struct StyleRefinement {
    properties: Vec<StyleProperty>,
}
impl Styled for StyleRefinement {
    fn styled(mut self, property: StyleProperty) -> Self {
        self.properties.push(property);
        self
    }
}
impl StyleRefinement {
    pub(super) fn apply(&self, style: &mut Style, look: &mut Appearance) {
        let mut resolved = std::mem::take(style);
        for property in &self.properties {
            resolved = property.apply(resolved, look);
        }
        *style = resolved;
    }
}

// Shared utility setters are typed data, never retained view closures.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub enum StyleProperty {
    Flex,
    Block,
    Hidden,
    Grid,
    GridColumns(usize),
    GridRows(usize),
    ColumnSpan(u16),
    RowSpan(u16),
    ColumnStart(i16),
    RowStart(i16),
    Column,
    Row,
    ColumnReverse,
    RowReverse,
    FlexOne,
    Grow(f32),
    Shrink(f32),
    Basis(Len),
    FlexAuto,
    FlexInitial,
    FlexNone,
    Wrap,
    WrapReverse,
    NoWrap,
    AlignContent(Justify),
    StretchContent,
    NormalContent,
    AlignSelfAuto,
    AlignSelfFlexStart,
    AlignSelfFlexEnd,
    Width(Len),
    Height(Len),
    MinWidth(Len),
    MinHeight(Len),
    MaxWidth(Len),
    MaxHeight(Len),
    Gap(Len),
    GapX(Len),
    GapY(Len),
    Padding(Len),
    PaddingX(Len),
    PaddingY(Len),
    PaddingTop(Len),
    PaddingRight(Len),
    PaddingBottom(Len),
    PaddingLeft(Len),
    Margin(Len),
    MarginX(Len),
    MarginY(Len),
    MarginTop(Len),
    MarginRight(Len),
    MarginBottom(Len),
    MarginLeft(Len),
    Absolute,
    Relative,
    Top(Len),
    Left(Len),
    Right(Len),
    Bottom(Len),
    InsetZero,
    Justify(Justify),
    AlignItems(Align),
    AlignSelf(Align),
    Visibility(bool),
    Clip(bool),
    TextWrap(bool),
    Background(Color),
    TextColor(Color),
    TextSize(f32),
    Bold(bool),
    Opacity(f32),
    Radius(f32),
    Corners(u8, f32),
    Border(f32),
    BorderSides(u8, f32),
    BorderColor(Color),
    Shadow(f32),
}
impl StyleProperty {
    #[inline]
    fn apply(&self, style: Style, look: &mut Appearance) -> Style {
        match self {
            Self::Visibility(value) => {
                look.visibility = Some(*value);
            }
            Self::Clip(value) => {
                look.clip = *value;
            }
            Self::TextWrap(value) => {
                look.text_wrap = Some(*value);
            }
            Self::Background(value) => {
                look.background = Some(value.clone());
            }
            Self::TextColor(value) => {
                look.text_color = Some(value.clone());
            }
            Self::TextSize(value) => {
                look.text_size = Some(*value);
            }
            Self::Bold(value) => {
                look.bold = Some(*value);
            }
            Self::Opacity(value) => {
                look.opacity = *value;
            }
            Self::Radius(value) => {
                look.rounding = super::box_geometry::corners(look.rounding, 15, *value);
            }
            Self::Corners(mask, value) => {
                look.rounding = super::box_geometry::corners(look.rounding, *mask, *value);
            }
            Self::BorderColor(value) => {
                look.border = Some(value.clone());
            }
            Self::Shadow(value) => {
                look.shadow = *value;
            }
            _ => {}
        }
        // Appearance-only changes leave solver style untouched.
        match self {
            Self::Flex => style.display_flex(),
            Self::Block => style.display_block(),
            Self::Hidden => style.hidden(true),
            Self::Grid => style.display_grid(),
            Self::GridColumns(value) => style.grid_columns(*value),
            Self::GridRows(value) => style.grid_rows(*value),
            Self::ColumnSpan(value) => style.column_span(*value),
            Self::RowSpan(value) => style.row_span(*value),
            Self::ColumnStart(value) => style.column_start(*value),
            Self::RowStart(value) => style.row_start(*value),
            Self::Column => style.flex_column(),
            Self::Row => style.flex_row(),
            Self::RowReverse => style.flex_row_reverse(),
            Self::ColumnReverse => style.flex_column_reverse(),
            Self::FlexOne => style.grow(1.0).shrink(1.0).basis(Len::Pct(0.0)),
            Self::FlexAuto => style.grow(1.0).shrink(1.0).basis(Len::Auto),
            Self::FlexInitial => style.grow(0.0).shrink(1.0).basis(Len::Auto),
            Self::FlexNone => style.grow(0.0).shrink(0.0).basis(Len::Auto),
            Self::Grow(value) => style.grow(*value),
            Self::Shrink(value) => style.shrink(*value),
            Self::Basis(value) => style.basis(*value),
            Self::Wrap => style.wrap(),
            Self::WrapReverse => style.wrap_reverse(),
            Self::NoWrap => style.nowrap(),
            Self::AlignContent(value) => style.align_content(*value),
            Self::StretchContent => style.stretch_content(),
            Self::NormalContent => style.normal_content(),
            Self::AlignSelfAuto => style.align_self_auto(),
            Self::AlignSelfFlexStart => style.align_self_flex_start(),
            Self::AlignSelfFlexEnd => style.align_self_flex_end(),
            Self::Width(value) => style.width(*value),
            Self::Height(value) => style.height(*value),
            Self::MinWidth(value) => style.min_width(*value),
            Self::MinHeight(value) => style.min_height(*value),
            Self::MaxWidth(value) => style.max_width(*value),
            Self::MaxHeight(value) => style.max_height(*value),
            Self::Gap(value) => style.gap(*value),
            Self::GapX(value) => style.gap_x(*value),
            Self::GapY(value) => style.gap_y(*value),
            Self::Padding(value) => style.padding(*value),
            Self::PaddingX(value) => style.padding_x(*value),
            Self::PaddingY(value) => style.padding_y(*value),
            Self::PaddingTop(value) => style.padding_top(*value),
            Self::PaddingRight(value) => style.padding_right(*value),
            Self::PaddingBottom(value) => style.padding_bottom(*value),
            Self::PaddingLeft(value) => style.padding_left(*value),
            Self::Margin(value) => style.margin(*value),
            Self::MarginX(value) => style.margin_x(*value),
            Self::MarginY(value) => style.margin_y(*value),
            Self::MarginTop(value) => style.margin_top(*value),
            Self::MarginRight(value) => style.margin_right(*value),
            Self::MarginBottom(value) => style.margin_bottom(*value),
            Self::MarginLeft(value) => style.margin_left(*value),
            Self::Absolute => style.absolute(),
            Self::Relative => style.relative(),
            Self::Top(value) => style.top(*value),
            Self::Left(value) => style.left(*value),
            Self::Right(value) => style.right(*value),
            Self::Bottom(value) => style.bottom(*value),
            Self::InsetZero => style.inset(0.0),
            Self::Justify(value) => style.justify(*value),
            Self::AlignItems(value) => style.items(*value),
            Self::AlignSelf(value) => style.align_self(*value),
            Self::Clip(value) => style.overflow(if *value {
                Overflow::Hidden
            } else {
                Overflow::Visible
            }),
            Self::Border(value) => style.border_sides(15, *value),
            Self::BorderSides(mask, value) => style.border_sides(*mask, *value),
            _ => style,
        }
    }
}
