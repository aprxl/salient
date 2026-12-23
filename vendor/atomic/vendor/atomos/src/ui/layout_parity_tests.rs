//! Regression geometry for the GPUI style workflow, using synthetic text only.
use super::tests::{Measure, text};
use super::*;

#[test]
fn flex_none_resets_an_earlier_zero_basis_to_the_declared_size() {
    let root = div()
        .flex()
        .w(120.0)
        .h(24.0)
        .child(div().id("fixed").flex_1().flex_none().w(40.0).min_w(0.0))
        .child(div().id("remaining").flex_1().min_w(0.0));
    let mut ui = Ui::new();
    ui.layout(
        &root.into_element(),
        Bounds::new(0.0, 0.0, 160.0, 80.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("fixed").unwrap().width, 40.0);
    assert_eq!(ui.bounds("remaining").unwrap().width, 80.0);
}

#[test]
fn flex_one_does_not_collapse_intrinsic_content_in_an_indefinite_main_axis() {
    let root = div().w(120.0).child(
        div()
            .id("intrinsic")
            .flex()
            .flex_col()
            .w_full()
            .child(div().id("item").flex_1().min_h(0.0).child(div().h(30.0))),
    );
    let mut ui = Ui::new();
    ui.layout(
        &root.into_element(),
        Bounds::new(0.0, 0.0, 160.0, 80.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("intrinsic").unwrap().height, 30.0);
    assert_eq!(ui.bounds("item").unwrap().height, 30.0);
}

#[test]
fn flex_one_restores_shrinking_and_explicit_basis_can_override_the_shorthand() {
    let root = div()
        .flex()
        .w(80.0)
        .h(24.0)
        .child(
            div()
                .id("flexible")
                .w(80.0)
                .min_w(0.0)
                .flex_shrink_0()
                .flex_1()
                .flex_basis(80.0),
        )
        .child(div().w(40.0).flex_none());
    let mut ui = Ui::new();
    ui.layout(
        &root.into_element(),
        Bounds::new(0.0, 0.0, 160.0, 80.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("flexible").unwrap().width, 40.0);
}

#[test]
fn auto_initial_and_weighted_flex_helpers_use_complete_gpui_shorthands() {
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 160.0, 80.0);
    let auto = div()
        .flex()
        .w(100.0)
        .h(24.0)
        .child(div().id("a").w(80.0).min_w(0.0).flex_none().flex_auto())
        .child(div().id("b").w(80.0).min_w(0.0));
    ui.layout(&auto.into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().width, 50.0);
    assert_eq!(ui.bounds("b").unwrap().width, 50.0);
    let initial = div()
        .flex()
        .w(120.0)
        .h(24.0)
        .child(div().id("a").w(40.0).min_w(0.0).flex_1().flex_initial())
        .child(div().w(40.0).flex_none());
    ui.layout(&initial.into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().width, 40.0);
    let grow = div()
        .flex()
        .w(100.0)
        .h(24.0)
        .child(div().id("a").w(20.0).min_w(0.0).flex_grow(2.0))
        .child(div().id("b").w(20.0).min_w(0.0).flex_grow_1());
    ui.layout(&grow.into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().width, 60.0);
    assert_eq!(ui.bounds("b").unwrap().width, 40.0);
    let shrink = div()
        .flex()
        .w(100.0)
        .h(24.0)
        .child(div().id("a").w(80.0).min_w(0.0).flex_shrink(2.0))
        .child(div().id("b").w(80.0).min_w(0.0).flex_shrink_1());
    ui.layout(&shrink.into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().width, 40.0);
    assert_eq!(ui.bounds("b").unwrap().width, 60.0);
}

#[test]
fn flex_shorthand_resets_work_in_state_refinements_and_resolve_layout_only_on_change() {
    let make = || {
        div()
            .flex()
            .w(120.0)
            .h(24.0)
            .child(
                div()
                    .id("a")
                    .w(40.0)
                    .min_w(0.0)
                    .flex_1()
                    .hover(|s| s.flex_none()),
            )
            .child(div().id("b").w(40.0).flex_none())
    };
    let bounds = Bounds::new(0.0, 0.0, 160.0, 80.0);
    let mut ui = Ui::new();
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    let solves = ui.layout_stats().solves;
    assert_eq!(ui.bounds("a").unwrap().width, 80.0);
    ui.pointer_move(Some((2.0, 2.0)), Duration::ZERO);
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().width, 40.0);
    assert_eq!(ui.bounds("b").unwrap().x, 40.0);
    let hovered_solves = ui.layout_stats().solves;
    assert_eq!(hovered_solves, solves + 1);
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.layout_stats().solves, hovered_solves);
}

#[test]
fn reverse_directions_keep_the_box_model_and_reset_without_changing_display() {
    let base = || {
        div()
            .id("parent")
            .flex()
            .w(100.0)
            .h(80.0)
            .p(4.0)
            .border(2.0)
            .gap(5.0)
            .items_start()
            .child(div().id("a").w(20.0).h(10.0).flex_none())
            .child(div().id("b").w(30.0).h(20.0).flex_none())
    };
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 120.0, 100.0);
    ui.layout(
        &base().flex_row_reverse().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("a"), Some(Bounds::new(74.0, 6.0, 20.0, 10.0)));
    assert_eq!(ui.bounds("b"), Some(Bounds::new(39.0, 6.0, 30.0, 20.0)));
    ui.layout(
        &base().flex_col_reverse().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("a"), Some(Bounds::new(6.0, 64.0, 20.0, 10.0)));
    assert_eq!(ui.bounds("b"), Some(Bounds::new(6.0, 39.0, 30.0, 20.0)));
    ui.layout(
        &base().flex_col_reverse().flex_row().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("a").unwrap().x, 6.0);
    assert_eq!(ui.bounds("b").unwrap().x, 31.0);
    let block = div()
        .w(100.0)
        .h(80.0)
        .flex_row_reverse()
        .child(div().id("a").size(20.0))
        .child(div().id("b").size(20.0));
    ui.layout(&block.into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().y, 0.0);
    assert_eq!(
        ui.bounds("b").unwrap().y,
        20.0,
        "direction setters do not opt into flex display"
    );
}

#[test]
fn wrap_reverse_and_nowrap_override_prior_wrap_settings_and_keep_the_gaps() {
    let make = || {
        div()
            .flex()
            .w(100.0)
            .h(100.0)
            .gap_x(5.0)
            .gap_y(4.0)
            .content_start()
            .items_start()
            .children(["a", "b", "c"].map(|id| div().id(id).w(40.0).h(10.0).flex_none()))
    };
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 160.0, 120.0);
    ui.layout(
        &make().flex_wrap().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("b").unwrap().x, 45.0);
    assert_eq!(ui.bounds("c").unwrap().y, 14.0);
    ui.layout(
        &make().flex_wrap().flex_wrap_reverse().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("a").unwrap().y, 90.0);
    assert_eq!(ui.bounds("c").unwrap().y, 76.0);
    ui.layout(
        &make().flex_wrap_reverse().flex_nowrap().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("a").unwrap().y, 0.0);
    assert_eq!(ui.bounds("c").unwrap().x, 90.0);
    ui.layout(
        &make()
            .flex_wrap_reverse()
            .flex_nowrap()
            .flex_wrap()
            .into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("c").unwrap().y, 14.0);
}

#[test]
fn wrapped_content_alignment_distributes_cross_axis_space_and_stretches_auto_lines() {
    type Refine = fn(Div<'static>) -> Div<'static>;
    let cases: [(Refine, [f32; 2]); 7] = [
        (|d| d.content_start(), [0.0, 10.0]),
        (|d| d.content_end(), [60.0, 70.0]),
        (|d| d.content_center(), [30.0, 40.0]),
        (|d| d.content_between(), [0.0, 70.0]),
        (|d| d.content_around(), [15.0, 55.0]),
        (|d| d.content_evenly(), [20.0, 50.0]),
        (|d| d.content_stretch(), [0.0, 40.0]),
    ];
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 160.0, 100.0);
    for (refine, ys) in cases {
        let root = refine(div().flex().flex_wrap().w(85.0).h(80.0).items_start())
            .children(["a", "b", "c"].map(|id| div().id(id).w(40.0).h(10.0).flex_none()));
        ui.layout(&root.into_element(), bounds, &text(), &Measure(1.0));
        assert_eq!([ui.bounds("a").unwrap().y, ui.bounds("c").unwrap().y], ys);
    }
    let stretch = div()
        .flex()
        .flex_wrap()
        .w(85.0)
        .h(80.0)
        .content_stretch()
        .items_stretch()
        .children(["a", "b", "c"].map(|id| div().id(id).w(40.0).flex_none().child(div().h(10.0))));
    ui.layout(&stretch.into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().height, 40.0);
    assert_eq!(ui.bounds("c").unwrap().height, 40.0);
}

#[test]
fn self_start_and_flex_start_have_distinct_edges_in_reverse_wrapping() {
    let root = div()
        .flex()
        .flex_wrap_reverse()
        .w(100.0)
        .h(80.0)
        .content_stretch()
        .items_start()
        .child(div().id("start").size(10.0).self_start())
        .child(div().id("flex-start").size(10.0).self_flex_start())
        .child(div().id("end").size(10.0).self_end())
        .child(div().id("flex-end").size(10.0).self_flex_end())
        .child(div().id("inherit").size(10.0).self_end().self_auto());
    let mut ui = Ui::new();
    ui.layout(
        &root.into_element(),
        Bounds::new(0.0, 0.0, 120.0, 100.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("start").unwrap().y, 0.0);
    assert_eq!(ui.bounds("flex-start").unwrap().y, 70.0);
    assert_eq!(ui.bounds("end").unwrap().y, 70.0);
    assert_eq!(ui.bounds("flex-end").unwrap().y, 0.0);
    assert_eq!(ui.bounds("inherit").unwrap().y, 70.0);
}

#[test]
fn reverse_wrap_and_content_refinements_update_hits_and_keep_the_solver_cached_when_unchanged() {
    let make = || {
        div()
            .id("parent")
            .flex()
            .flex_wrap()
            .w(85.0)
            .h(80.0)
            .content_start()
            .items_start()
            .hover(|s| s.flex_row_reverse().flex_wrap_reverse().content_end())
            .children(
                ["a", "b", "c"].map(|id| div().id(id).w(40.0).h(10.0).flex_none().on_action(7)),
            )
    };
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 120.0, 100.0);
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    let solves = ui.layout_stats().solves;
    ui.pointer_move(Some((80.0, 60.0)), Duration::ZERO);
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().x, 45.0);
    assert_eq!(ui.bounds("a").unwrap().y, 10.0);
    assert_eq!(ui.bounds("c").unwrap().y, 0.0);
    assert_eq!(ui.layout_stats().solves, solves + 1);
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.layout_stats().solves, solves + 1);
    ui.pointer_move(Some((50.0, 15.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert!(
        ui.responses()
            .any(|r| r.is("a") && r.event == Event::Click && r.action == Some(7))
    );
}

#[test]
fn content_helpers_align_implicit_grid_rows_and_stretch_can_reset_an_end_refinement() {
    let bounds = Bounds::new(0.0, 0.0, 120.0, 100.0);
    let mut ui = Ui::new();
    let grid = div()
        .grid()
        .grid_cols_2()
        .w(100.0)
        .h(80.0)
        .content_end()
        .items_start()
        .children(["a", "b", "c"].map(|id| div().id(id).size(10.0)));
    ui.layout(&grid.into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().y, 60.0);
    assert_eq!(ui.bounds("c").unwrap().y, 70.0);
    let make = || {
        div()
            .id("parent")
            .flex()
            .flex_wrap()
            .w(85.0)
            .h(80.0)
            .content_end()
            .items_stretch()
            .hover(|s| s.content_stretch())
            .children(
                ["a", "b", "c"].map(|id| div().id(id).w(40.0).flex_none().child(div().h(10.0))),
            )
    };
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().y, 60.0);
    ui.pointer_move(Some((80.0, 20.0)), Duration::ZERO);
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds("a").unwrap().y, 0.0);
    assert_eq!(ui.bounds("a").unwrap().height, 40.0);
    assert_eq!(ui.bounds("c").unwrap().y, 40.0);
}

#[test]
fn explicit_justify_start_and_end_keep_css_edges_when_the_main_axis_is_reversed() {
    let make = || {
        div()
            .flex()
            .flex_row_reverse()
            .w(100.0)
            .h(20.0)
            .gap(5.0)
            .child(div().id("a").w(20.0).h(10.0).flex_none())
            .child(div().id("b").w(30.0).h(10.0).flex_none())
    };
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 120.0, 100.0);
    ui.layout(
        &make().justify_start().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("a").unwrap().x, 35.0);
    assert_eq!(ui.bounds("b").unwrap().x, 0.0);
    ui.layout(
        &make().justify_end().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("a").unwrap().x, 80.0);
    assert_eq!(ui.bounds("b").unwrap().x, 45.0);
}

#[test]
fn content_normal_resets_an_earlier_explicit_content_alignment() {
    let root = div()
        .flex()
        .flex_wrap()
        .w(85.0)
        .h(80.0)
        .items_stretch()
        .content_end()
        .content_normal()
        .children(["a", "b", "c"].map(|id| div().id(id).w(40.0).flex_none().child(div().h(10.0))));
    let mut ui = Ui::new();
    ui.layout(
        &root.into_element(),
        Bounds::new(0.0, 0.0, 120.0, 100.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("a").unwrap().y, 0.0);
    assert_eq!(ui.bounds("a").unwrap().height, 40.0);
    assert_eq!(ui.bounds("c").unwrap().y, 40.0);
}
