use super::tests::{Measure, text};
use super::*;

fn click(ui: &mut Ui, point: (f32, f32)) -> bool {
    ui.responses().for_each(drop);
    ui.pointer_move(Some(point), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.responses()
        .any(|r| r.event == Event::Click && r.action == Some(7))
}
#[test]
fn individual_border_edges_and_padding_share_the_solved_box_model() {
    let root = div()
        .id("box")
        .w(80.0)
        .h(60.0)
        .border_2()
        .border_t(px(1.0))
        .border_r_3()
        .border_b_4()
        .border_l_5()
        .p(2.0)
        .child(div().id("content").size_full());
    let mut ui = Ui::new();
    ui.layout(
        &root.into_element(),
        Bounds::new(0.0, 0.0, 100.0, 80.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(
        ui.bounds("content"),
        Some(Bounds::new(7.0, 3.0, 68.0, 51.0))
    );
    let node = ui
        .hits
        .iter()
        .find(|hit| hit.id == ElementId::from("box").value())
        .unwrap()
        .node;
    assert_eq!(
        ui.layout.padding_box(node),
        Bounds::new(5.0, 1.0, 72.0, 55.0)
    );
}
#[test]
fn axis_and_uniform_border_resets_preserve_explicit_zero_edges() {
    let make = |reset| {
        div()
            .w(80.0)
            .h(60.0)
            .border_8()
            .border_x(1.0)
            .border_y(3.0)
            .border_l_0()
            .when(reset, |d| d.border_0().border_b_2())
            .child(div().id("content").size_full())
    };
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 100.0, 80.0);
    ui.layout(&make(false).into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(
        ui.bounds("content"),
        Some(Bounds::new(0.0, 3.0, 79.0, 54.0))
    );
    ui.layout(&make(true).into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(
        ui.bounds("content"),
        Some(Bounds::new(0.0, 0.0, 80.0, 58.0))
    );
}
#[test]
fn corner_groups_resets_and_focus_refinements_match_rounded_hit_clips_without_solves() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let make = || {
        div()
            .id("box")
            .track_focus(&focus)
            .w(80.0)
            .h(60.0)
            .rounded_l_lg()
            .rounded_t(px(4.0))
            .rounded_br_xl()
            .rounded_bl_none()
            .overflow_hidden()
            .focus(|s| s.rounded_tl_none().rounded_bl_sm())
            .child(div().size_full().on_action(7))
    };
    let bounds = Bounds::new(0.0, 0.0, 100.0, 80.0);
    let mut window = Window::new(bounds, 1.0, Duration::ZERO);
    let mut ui = Ui::new();
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert!(!click(&mut ui, (0.5, 0.5)));
    assert!(!click(&mut ui, (79.5, 0.5)));
    assert!(!click(&mut ui, (79.5, 59.5)));
    assert!(click(&mut ui, (0.5, 59.5)));
    let solves = ui.layout_stats().solves;
    window.focus(&focus, &mut cx);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(ui.layout_stats().solves, solves);
    assert!(click(&mut ui, (0.5, 0.5)));
    assert!(!click(&mut ui, (0.5, 59.5)));
}
#[test]
fn oversized_corner_radius_uses_gpuis_half_shorter_side_limit() {
    let root = div()
        .w(32.0)
        .h(16.0)
        .rounded_tl_full()
        .overflow_hidden()
        .child(div().size_full().on_action(7));
    let mut ui = Ui::new();
    ui.layout(
        &root.into_element(),
        Bounds::new(0.0, 0.0, 100.0, 80.0),
        &text(),
        &Measure(1.0),
    );
    assert!(!click(&mut ui, (0.5, 0.5)));
    assert!(click(&mut ui, (6.0, 1.0)));
    assert!(
        click(&mut ui, (31.5, 0.5)),
        "the unrounded corner stays square"
    );
}
#[test]
fn border_width_refinements_relayout_once_and_rounding_never_changes_layout_space() {
    let make = || {
        div()
            .id("box")
            .w(80.0)
            .h(60.0)
            .border_2()
            .rounded_lg()
            .hover(|s| s.border_t_0().border_r_4().rounded_r_none())
            .child(div().id("content").size_full())
    };
    let bounds = Bounds::new(0.0, 0.0, 100.0, 80.0);
    let mut ui = Ui::new();
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    let solves = ui.layout_stats().solves;
    assert_eq!(
        ui.bounds("content"),
        Some(Bounds::new(2.0, 2.0, 76.0, 56.0))
    );
    ui.pointer_move(Some((40.0, 30.0)), Duration::ZERO);
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(
        ui.bounds("content"),
        Some(Bounds::new(2.0, 0.0, 74.0, 58.0))
    );
    assert_eq!(ui.layout_stats().solves, solves + 1);
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.layout_stats().solves, solves + 1);
}
#[test]
fn nonfinite_and_negative_absolute_box_lengths_have_consistent_zero_geometry() {
    let root = div()
        .w(32.0)
        .h(24.0)
        .border(f32::INFINITY)
        .border_t(f32::NAN)
        .border_l(-4.0)
        .rounded(f32::INFINITY)
        .child(div().id("content").size_full());
    let mut ui = Ui::new();
    ui.layout(
        &root.into_element(),
        Bounds::new(0.0, 0.0, 100.0, 80.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(
        ui.bounds("content"),
        Some(Bounds::new(0.0, 0.0, 32.0, 24.0))
    );
}
