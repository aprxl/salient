use super::*;
use crate::renderer::{Font, FontParameters};

pub(super) struct Measure(pub(super) f32);
impl Measurer for Measure {
    fn scale_factor(&self) -> f32 {
        self.0
    }
    fn text_size(
        &self,
        text: &str,
        _: &Font,
        params: &FontParameters,
        _: Option<f32>,
    ) -> (f32, f32) {
        (text.len() as f32 * params.size * 0.5, params.size)
    }
}
pub(super) fn text() -> TextStyle {
    TextStyle::new(
        Font::Named("monospace".into()),
        FontParameters::new(16.0),
        rgb(0xffffff),
    )
}

#[test]
fn hello_world_chain_preserves_column_and_row_direction_and_spacing() {
    let root = div()
        .flex()
        .flex_col()
        .gap_3()
        .bg(rgb(0x505050))
        .size(px(500.0))
        .justify_center()
        .items_center()
        .shadow_lg()
        .border_1()
        .border_color(rgb(0x0000ff))
        .text_xl()
        .text_color(rgb(0xffffff))
        .child("Hello, Puppy!")
        .child(
            div()
                .id(100)
                .flex()
                .gap_2()
                .child(div().id(1).size_8().bg(rgb(0xff0000)))
                .child(div().id(2).size_8().bg(rgb(0x00ff00))),
        );
    let mut ui = Ui::new();
    ui.layout(
        &root.into_element(),
        Bounds::new(0.0, 0.0, 600.0, 600.0),
        &text(),
        &Measure(1.0),
    );
    let a = ui.bounds(1).unwrap();
    let b = ui.bounds(2).unwrap();
    assert_eq!(a.width, 32.0);
    assert_eq!(a.height, 32.0);
    assert_eq!(b.x - a.right(), 8.0);
    assert_eq!(a.y, b.y);
    let row = ui.bounds(100).unwrap();
    assert_eq!(row.width, 72.0);
}

#[test]
fn padding_borders_and_fractional_dpi_share_pixel_exact_edges() {
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let mut ui = Ui::new();
        let root = div()
            .flex()
            .size_full()
            .p(3.0)
            .border(1.0)
            .child(div().id(1).flex_1())
            .child(div().id(2).flex_1())
            .into_element();
        ui.layout(
            &root,
            Bounds::new(0.0, 0.0, 101.0, 51.0),
            &text(),
            &Measure(scale),
        );
        let a = ui.bounds(1).unwrap();
        let b = ui.bounds(2).unwrap();
        assert!((a.right() - b.x).abs() < 0.001);
        for edge in [a.x, a.y, a.right(), a.bottom(), b.right()] {
            assert!((edge * scale - (edge * scale).round()).abs() < 0.001);
        }
    }
}

#[test]
fn pointer_capture_cancels_click_outside_and_clips_overflow() {
    let mut ui = Ui::new();
    let root = div()
        .size(20.0)
        .overflow_hidden()
        .child(div().id(1).size(50.0).flex_shrink_0().on_action(42))
        .into_element();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 100.0, 100.0),
        &text(),
        &Measure(1.0),
    );
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_move(Some((25.0, 5.0)), Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert!(!ui.responses().any(|r| r.event == Event::Click));
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert!(ui.responses().any(|r| r.action == Some(42)));
}

#[test]
fn absolute_percentages_resolve_against_the_component_not_the_window() {
    let mut ui = Ui::new();
    let root = div()
        .w(450.0)
        .h(20.0)
        .child(
            div()
                .w(117.0)
                .h(20.0)
                .child(div().id(1).absolute().top(3.0).left(0.0).w_full().h(14.0)),
        )
        .into_element();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 450.0, 20.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds(1).unwrap(), Bounds::new(0.0, 3.0, 117.0, 14.0));
}

#[test]
fn render_views_snapshot_state_and_request_redraw() {
    struct HelloWorld {
        text: String,
    }
    impl Render for HelloWorld {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            cx.notify();
            div().flex().flex_col().child(self.text.clone())
        }
    }
    let hello = HelloWorld {
        text: "Hello, Puppy!".into(),
    };
    let mut window = Window::new(Bounds::new(0.0, 0.0, 500.0, 500.0), 1.0, Duration::ZERO);
    let mut cx = App::default();
    let hello = cx.new(|_| hello);
    let mut ui = Ui::new();
    hello.update(&mut cx, |hello, cx| {
        let root = hello.render(&mut window, cx).into_element();
        ui.layout(&root, window.bounds, &text(), &Measure(1.0));
    });
    assert!(cx.take_redraw());
    assert!(!cx.take_redraw());
}

#[test]
fn replacing_a_container_with_a_canvas_drops_its_retained_children() {
    let mut ui = Ui::new();
    let first = div()
        .w(100.0)
        .h(20.0)
        .child(div().w(100.0).h(20.0).child("old child"))
        .into_element();
    ui.layout(
        &first,
        Bounds::new(0.0, 0.0, 100.0, 20.0),
        &text(),
        &Measure(1.0),
    );
    let next = div()
        .w(100.0)
        .h(20.0)
        .child(canvas(Style::new().size(100.0, 20.0), |_, _, _| {}))
        .into_element();
    ui.layout(
        &next,
        Bounds::new(0.0, 0.0, 100.0, 20.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.layout.children(ui.nodes[1]).count(), 0);
    assert_eq!(ui.layout.len(), 3, "storage root, div, canvas");
}

#[test]
fn nested_hover_keeps_the_parent_active_and_clicks_bubble_from_the_child() {
    let mut ui = Ui::new();
    let root = div()
        .id(1)
        .w(100.0)
        .h(50.0)
        .on_action(9)
        .child(div().id(2).size(30.0).on_action(7))
        .into_element();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 100.0, 50.0),
        &text(),
        &Measure(1.0),
    );
    ui.pointer_move(Some((80.0, 20.0)), Duration::ZERO);
    assert_eq!(
        ui.responses().map(|r| (r.id, r.event)).collect::<Vec<_>>(),
        vec![(1, Event::Hover)]
    );
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    assert_eq!(
        ui.responses().map(|r| (r.id, r.event)).collect::<Vec<_>>(),
        vec![(2, Event::Hover)]
    );
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert_eq!(
        ui.responses().filter_map(|r| r.action).collect::<Vec<_>>(),
        vec![7, 9]
    );
    ui.pointer_move(None, Duration::ZERO);
    assert_eq!(
        ui.responses().map(|r| (r.id, r.event)).collect::<Vec<_>>(),
        vec![(2, Event::Leave), (1, Event::Leave)]
    );
}

#[test]
fn anonymous_elements_receive_clicks_and_deactivation_cancels_capture() {
    let mut ui = Ui::new();
    let root = div().size(30.0).on_action(42).into_element();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 30.0, 30.0),
        &text(),
        &Measure(1.0),
    );
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert_eq!(
        ui.responses().filter_map(|r| r.action).collect::<Vec<_>>(),
        vec![42]
    );
    ui.pointer_down(Duration::ZERO);
    ui.deactivate(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert!(!ui.responses().any(|r| r.event == Event::Click));
}

#[test]
fn repeated_child_ids_under_different_parents_have_independent_motion() {
    let mut ui = Ui::new();
    let timing = Transition::default();
    let root = div()
        .flex()
        .w(100.0)
        .h(50.0)
        .child(
            div()
                .id(10)
                .flex_1()
                .h(50.0)
                .child(div().id(1).size(50.0).on_event(
                    Event::Hover,
                    Effect::default().opacity(0.8),
                    timing,
                )),
        )
        .child(
            div()
                .id(20)
                .flex_1()
                .h(50.0)
                .child(div().id(1).size(50.0).on_event(
                    Event::Hover,
                    Effect::default().opacity(0.2),
                    timing,
                )),
        )
        .into_element();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 100.0, 50.0),
        &text(),
        &Measure(1.0),
    );
    ui.pointer_move(Some((75.0, 10.0)), Duration::ZERO);
    ui.pointer_move(Some((25.0, 10.0)), Duration::ZERO);
    let mut opacity: Vec<_> = ui
        .motions
        .values()
        .map(|motion| motion.sample(Duration::from_secs(1), false).opacity)
        .collect();
    opacity.sort_by(f32::total_cmp);
    assert_eq!(opacity.len(), 2);
    assert!((opacity[0] - 0.2).abs() < 0.0001);
    assert!((opacity[1] - 0.8).abs() < 0.0001);
}

#[test]
fn grid_tracks_spans_gaps_and_fractional_edges_follow_the_same_box_model() {
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut ui = Ui::new();
        let root = div()
            .grid()
            .grid_cols_3()
            .grid_rows(2)
            .w(320.0)
            .h(120.0)
            .p(10.0)
            .gap(10.0)
            .child(div().id(1).col_span(2))
            .child(div().id(2))
            .child(div().id(3))
            .into_element();
        ui.layout(
            &root,
            Bounds::new(0.0, 0.0, 320.0, 120.0),
            &text(),
            &Measure(scale),
        );
        let a = ui.bounds(1).unwrap();
        let b = ui.bounds(2).unwrap();
        let c = ui.bounds(3).unwrap();
        assert!((b.x - a.right() - 10.0).abs() <= 1.0 / scale);
        assert!((c.y - a.bottom() - 10.0).abs() <= 1.0 / scale);
        assert!((b.right() - 310.0).abs() <= 1.0 / scale);
        assert!(a.width > b.width * 1.9);
        for edge in [a.x, a.y, a.right(), a.bottom(), b.x, b.right(), c.y] {
            assert!((edge * scale - (edge * scale).round()).abs() < 0.001);
        }
    }
}

#[test]
fn display_changes_preserve_sizing_and_auto_margins_absorb_remaining_space() {
    let mut ui = Ui::new();
    let root = div()
        .w(300.0)
        .h(80.0)
        .grid()
        .grid_cols_2()
        .flex()
        .child(div().id(1).size(20.0).flex_shrink_0())
        .child(div().id(2).size(20.0).flex_shrink_0().ml(auto()))
        .into_element();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 300.0, 80.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds(1).unwrap().x, 0.0);
    assert_eq!(ui.bounds(2).unwrap().x, 280.0);
    let block = div()
        .block()
        .w(100.0)
        .h(100.0)
        .child(div().id(1).size(20.0))
        .child(div().id(2).size(20.0))
        .into_element();
    ui.layout(
        &block,
        Bounds::new(0.0, 0.0, 100.0, 100.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds(2).unwrap().y, 20.0);
}

#[test]
fn named_ids_and_animated_hit_boxes_match_the_rendered_offset() {
    let mut ui = Ui::new();
    let root = div()
        .id("button")
        .size(20.0)
        .on_action(42)
        .on_event(
            Event::Press,
            Effect::default().offset(8.0, 4.0),
            Transition::default()
                .duration(Duration::from_millis(100))
                .easing(Easing::Linear),
        )
        .into_element();
    let bounds = Bounds::new(0.0, 0.0, 100.0, 100.0);
    ui.layout_at(&root, bounds, &text(), &Measure(1.25), Duration::ZERO);
    ui.trigger("button", Event::Press, Duration::ZERO);
    ui.layout_at(
        &root,
        bounds,
        &text(),
        &Measure(1.25),
        Duration::from_millis(50),
    );
    let shifted = ui.bounds("button").unwrap();
    assert!((shifted.x - 4.0).abs() < 0.001);
    assert!((shifted.y - 2.4).abs() < 0.001);
    ui.pointer_move(Some((1.0, 1.0)), Duration::from_millis(50));
    ui.pointer_down(Duration::from_millis(50));
    ui.pointer_up(Duration::from_millis(50));
    assert!(!ui.responses().any(|r| r.event == Event::Click));
    ui.pointer_move(Some((10.0, 10.0)), Duration::from_millis(50));
    ui.pointer_down(Duration::from_millis(50));
    ui.pointer_up(Duration::from_millis(50));
    assert!(
        ui.responses()
            .any(|r| r.is("button") && r.action == Some(42))
    );
}

#[test]
fn removing_dynamic_nodes_releases_motion_and_capture_without_reusing_their_actions() {
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 40.0, 40.0);
    for id in 1..1000u64 {
        let root = div()
            .id(id)
            .size(40.0)
            .on_action(id)
            .on_event(
                Event::Hover,
                Effect::default().opacity(0.5),
                Transition::default(),
            )
            .into_element();
        ui.layout(&root, bounds, &text(), &Measure(1.0));
        ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
        ui.pointer_down(Duration::ZERO);
        assert_eq!(ui.motions.len(), 1);
        let replacement = div()
            .id(id + 10000)
            .size(40.0)
            .on_action(id + 10000)
            .into_element();
        ui.layout(&replacement, bounds, &text(), &Measure(1.0));
        ui.pointer_up(Duration::ZERO);
        assert_eq!(ui.motions.len(), 0);
        assert!(!ui.responses().any(|r| r.event == Event::Click));
        assert_eq!(ui.layout_stats().nodes, 2);
    }
}

#[test]
fn hidden_subtrees_have_no_hits_and_do_not_shift_later_node_indices() {
    let mut ui = Ui::new();
    let root = div()
        .flex()
        .w(100.0)
        .h(30.0)
        .child(div().id(1).size(20.0))
        .child(
            div()
                .id(2)
                .hidden()
                .size(50.0)
                .child(div().id(3).size(30.0).on_action(3)),
        )
        .child(div().id(4).size(20.0).on_action(4))
        .into_element();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 100.0, 30.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds(2), None);
    assert_eq!(ui.bounds(3), None);
    assert_eq!(ui.bounds(4).unwrap().x, 20.0);
    ui.pointer_move(Some((25.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert_eq!(
        ui.responses().filter_map(|r| r.action).collect::<Vec<_>>(),
        vec![4]
    );
}

#[test]
fn invisible_keeps_layout_and_explicitly_visible_children_can_receive_input() {
    let mut ui = Ui::new();
    let root = div()
        .flex()
        .w(100.0)
        .h(40.0)
        .child(
            div()
                .id(1)
                .invisible()
                .size(50.0)
                .on_action(9)
                .child(div().id(2).visible().size(20.0).on_action(7)),
        )
        .child(div().id(3).size(20.0))
        .into_element();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 100.0, 40.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds(1), None);
    assert_eq!(ui.bounds(3).unwrap().x, 50.0);
    ui.pointer_move(Some((35.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert!(!ui.responses().any(|r| r.event == Event::Click));
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert_eq!(
        ui.responses().filter_map(|r| r.action).collect::<Vec<_>>(),
        vec![7, 9]
    );
}

#[test]
fn text_wrapping_and_nowrap_use_the_same_inherited_rules_as_the_renderer() {
    struct Wrapped;
    impl Measurer for Wrapped {
        fn text_size(
            &self,
            text: &str,
            _: &Font,
            _: &FontParameters,
            max: Option<f32>,
        ) -> (f32, f32) {
            let full = text.len() as f32 * 8.0;
            match max {
                Some(w) if w > 0.0 => (full.min(w), (full / w).ceil() * 10.0),
                _ => (full, 10.0),
            }
        }
    }
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 50.0, 100.0);
    let wrap = div()
        .flex_col()
        .w(50.0)
        .child("one two three")
        .into_element();
    ui.layout(&wrap, bounds, &text(), &Wrapped);
    assert_eq!(ui.layout.rect(ui.nodes[1]).height, 30.0);
    let nowrap = div()
        .flex_col()
        .w(50.0)
        .whitespace_nowrap()
        .child("one two three")
        .into_element();
    ui.layout(&nowrap, bounds, &text(), &Wrapped);
    assert_eq!(ui.layout.rect(ui.nodes[1]).height, 10.0);
}

fn resolved_look(ui: &Ui, id: impl Into<ElementId>) -> &Appearance {
    let id = id.into().value();
    let node = ui.hits.iter().find(|hit| hit.id == id).unwrap().node;
    &ui.looks[&node]
}

#[test]
fn refinements_preserve_unspecified_properties_and_explicit_default_resets() {
    let root = div()
        .id(1)
        .w(100.0)
        .h(60.0)
        .p(10.0)
        .bg(red())
        .opacity(0.4)
        .font_bold()
        .shadow_lg()
        .focus(|s| s.bg(blue()))
        .hover(|s| s.p(0.0).opacity(1.0).font_normal().shadow_none())
        .active(|s| s.bg(green()))
        .child(div().id(2).size(20.0))
        .into_element();
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 200.0, 100.0);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds(2).unwrap().x, 10.0);
    ui.focus(Some(1), Duration::ZERO);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(resolved_look(&ui, 1).background, Some(blue()));
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds(1).unwrap().width, 100.0);
    assert_eq!(ui.bounds(2).unwrap().x, 0.0);
    assert_eq!(resolved_look(&ui, 1).background, Some(blue()));
    assert_eq!(resolved_look(&ui, 1).opacity, 1.0);
    assert_eq!(resolved_look(&ui, 1).shadow, 0.0);
    assert_eq!(
        text_for(resolved_look(&ui, 1), &text()).params.weight,
        text().params.weight
    );
    ui.pointer_down(Duration::ZERO);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(resolved_look(&ui, 1).background, Some(green()));
    ui.pointer_up(Duration::ZERO);
    ui.pointer_move(None, Duration::ZERO);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds(2).unwrap().x, 10.0);
    assert_eq!(resolved_look(&ui, 1).opacity, 0.4);
    assert_eq!(resolved_look(&ui, 1).shadow, 15.0);
    assert_eq!(resolved_look(&ui, 1).background, Some(blue()));
    ui.focus(None, Duration::ZERO);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(resolved_look(&ui, 1).background, Some(red()));
}

#[test]
fn paint_only_refinements_never_dirty_the_solver_and_callbacks_run_once() {
    let calls = std::cell::Cell::new(0);
    let root = div()
        .id(1)
        .size(50.0)
        .hover(|s| {
            calls.set(calls.get() + 1);
            s.bg(blue()).border_color(red()).opacity(0.8)
        })
        .into_element();
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 100.0, 100.0);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    let solves = ui.layout_stats().solves;
    let node = ui.nodes[0];
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    for _ in 0..100 {
        ui.layout(&root, bounds, &text(), &Measure(1.0));
        assert_eq!(ui.layout_stats().solves, solves);
        assert_eq!(ui.nodes[0], node);
        assert_eq!(resolved_look(&ui, 1).background, Some(blue()));
    }
    ui.pointer_move(None, Duration::ZERO);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(ui.layout_stats().solves, solves);
    assert_eq!(calls.get(), 1);
}

#[test]
fn active_layout_is_resolved_once_without_base_style_churn() {
    let root = div()
        .id(1)
        .w(40.0)
        .h(30.0)
        .active(|s| s.w(80.0))
        .child(div().id(2).size_full())
        .into_element();
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 100.0, 100.0);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    let original_solves = ui.layout_stats().solves;
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds(2).unwrap().width, 80.0);
    assert_eq!(ui.layout_stats().solves, original_solves + 1);
    for _ in 0..100 {
        ui.layout(&root, bounds, &text(), &Measure(1.0));
        assert_eq!(ui.layout_stats().solves, original_solves + 1);
    }
    ui.pointer_move(None, Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds(2).unwrap().width, 40.0);
    assert_eq!(ui.layout_stats().solves, original_solves + 2);
}

#[test]
fn refinements_follow_scoped_node_identity_including_anonymous_elements() {
    let make = || {
        div()
            .flex()
            .size_full()
            .children((1..=2).map(|parent| {
                div()
                    .id(parent)
                    .size(40.0)
                    .child(div().id(3).size_full().hover(|s| s.bg(blue())))
            }))
            .child(div().size(40.0).hover(|s| s.bg(green())))
            .into_element()
    };
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 140.0, 50.0);
    ui.layout(&make(), bounds, &text(), &Measure(1.0));
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.layout(&make(), bounds, &text(), &Measure(1.0));
    let children: Vec<_> = ui.hits.iter().filter(|h| h.id == 3).collect();
    assert_eq!(children.len(), 2);
    assert_eq!(ui.looks[&children[0].node].background, Some(blue()));
    assert_eq!(ui.looks[&children[1].node].background, None);
    ui.pointer_move(Some((85.0, 5.0)), Duration::ZERO);
    ui.layout(&make(), bounds, &text(), &Measure(1.0));
    let anonymous = ui.hits.last().unwrap().node;
    assert_eq!(ui.looks[&anonymous].background, Some(green()));
    ui.layout(
        &div().size_full().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert!(ui.looks.is_empty());
    assert!(ui.hovered.is_empty());
    ui.layout(&make(), bounds, &text(), &Measure(1.0));
    assert!(ui.looks.values().all(|look| look.background.is_none()));
}

#[test]
fn refined_text_style_remeasures_descendants_and_resets_inherited_weight() {
    let root = div()
        .id(1)
        .w(150.0)
        .h(80.0)
        .items_start()
        .font_bold()
        .hover(|s| s.text_size(24.0))
        .child(div().id(2).font_normal().child("test"))
        .into_element();
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 200.0, 100.0);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds(2).unwrap().height, 16.0);
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.layout(&root, bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds(2).unwrap().height, 24.0);
    let inherited = text_for(resolved_look(&ui, 1), &text());
    let Element::Div(root) = root else {
        panic!("div")
    };
    let Element::Div(child) = &root.children[0] else {
        panic!("div")
    };
    assert_eq!(
        text_for(&child.look, &inherited).params.weight,
        text().params.weight
    );
}

fn event_window() -> Window {
    Window::new(Bounds::new(0.0, 0.0, 120.0, 80.0), 1.0, Duration::ZERO)
}

#[test]
fn context_listener_updates_live_view_state_and_does_not_keep_it_alive() {
    struct Counter {
        value: usize,
        position: Option<(f32, f32)>,
    }
    impl Render for Counter {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("counter")
                .size(40.0)
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                    this.value += 1;
                    this.position = event.mouse_position();
                    cx.notify();
                }))
                .child(format!("{}", self.value))
        }
    }
    let mut cx = App::default();
    let counter = cx.new(|_| Counter {
        value: 1,
        position: None,
    });
    let weak = counter.downgrade();
    let mut window = event_window();
    let mut ui = Ui::new();
    counter.update(&mut cx, |counter, cx| {
        let root = counter.render(&mut window, cx).into_element();
        ui.layout(&root, window.bounds, &text(), &Measure(1.0));
    });
    counter.update(&mut cx, |counter, _| counter.value = 40);
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::from_millis(20));
    assert_eq!(
        counter.read(&cx).value,
        40,
        "input queues callbacks until dispatch"
    );
    assert!(ui.dispatch_events(&mut window, &mut cx));
    assert_eq!(
        counter.read(&cx).value,
        41,
        "the listener uses live state, not a render snapshot"
    );
    assert_eq!(counter.read(&cx).position, Some((5.0, 5.0)));
    assert!(!ui.dispatch_events(&mut window, &mut cx));
    drop(counter);
    assert!(
        weak.upgrade().is_none(),
        "retained UI listeners hold only a weak view handle"
    );
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert!(!ui.dispatch_events(&mut window, &mut cx));
}

#[test]
fn callback_stop_propagation_affects_one_bubble_and_not_later_input() {
    use std::cell::RefCell;
    let log = Rc::new(RefCell::new(Vec::new()));
    let parent = log.clone();
    let child = log.clone();
    let release_parent = log.clone();
    let release_child = log.clone();
    let root = div()
        .id(1)
        .w(100.0)
        .h(60.0)
        .on_click(move |_, _, _| parent.borrow_mut().push("parent click"))
        .listen(Event::Release, move |_, _, _| {
            release_parent.borrow_mut().push("parent release")
        })
        .child(
            div()
                .id(2)
                .size(30.0)
                .listen(Event::Release, move |_, _, _| {
                    release_child.borrow_mut().push("child release")
                })
                .on_click(move |_, _, cx| {
                    child.borrow_mut().push("child click");
                    cx.stop_propagation();
                }),
        )
        .into_element();
    let mut ui = Ui::new();
    let mut window = event_window();
    let mut cx = App::default();
    ui.layout(&root, window.bounds, &text(), &Measure(1.0));
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(
        &*log.borrow(),
        &["child release", "parent release", "child click"]
    );
    log.borrow_mut().clear();
    ui.pointer_move(Some((80.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(&*log.borrow(), &["parent release", "parent click"]);
}

#[test]
fn queued_click_keeps_its_painted_handler_and_removal_cancels_it() {
    let value = Rc::new(std::cell::Cell::new(0));
    let make = |id, amount| {
        let value = value.clone();
        div()
            .id(id)
            .size(40.0)
            .on_click(move |_, _, _| value.set(value.get() + amount))
            .into_element()
    };
    let mut ui = Ui::new();
    let mut window = event_window();
    let mut cx = App::default();
    ui.layout(&make(1, 1), window.bounds, &text(), &Measure(1.0));
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.layout(&make(1, 10), window.bounds, &text(), &Measure(1.0));
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(
        value.get(),
        1,
        "a queued click uses its own rendered handler"
    );
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.layout(&make(2, 100), window.bounds, &text(), &Measure(1.0));
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(
        value.get(),
        1,
        "a removed node cannot invoke its old handler"
    );
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(value.get(), 101);
}

#[test]
fn anonymous_click_and_hover_listeners_are_interactive_without_an_action_id() {
    let hovered = Rc::new(std::cell::RefCell::new(Vec::new()));
    let clicked = Rc::new(std::cell::Cell::new(0));
    let hovering = hovered.clone();
    let clicking = clicked.clone();
    let root = div()
        .size(40.0)
        .on_hover(move |value, _, _| hovering.borrow_mut().push(*value))
        .on_click(move |_, _, _| clicking.set(clicking.get() + 1))
        .into_element();
    let mut ui = Ui::new();
    let mut window = event_window();
    let mut cx = App::default();
    ui.layout(&root, window.bounds, &text(), &Measure(1.0));
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_move(Some((6.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_move(None, Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(&*hovered.borrow(), &[true, false]);
    assert_eq!(clicked.get(), 0, "releasing outside cancels click");
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(clicked.get(), 1);
    ui.clear();
    assert!(ui.pending.is_empty());
}

#[test]
fn nested_rounded_clip_masks_exclude_unpainted_corners_from_input() {
    let root = div()
        .size(60.0)
        .rounded(24.0)
        .overflow_hidden()
        .child(
            div()
                .size(30.0)
                .overflow_hidden()
                .child(div().id(2).size_full().on_action(42)),
        )
        .into_element();
    let mut ui = Ui::new();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 80.0, 80.0),
        &text(),
        &Measure(1.25),
    );
    ui.pointer_move(Some((1.0, 1.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert!(!ui.responses().any(|response| response.action.is_some()));
    ui.pointer_move(Some((25.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert!(ui.responses().any(|response| response.action == Some(42)));
    let clips = ui.clips.len();
    for _ in 0..100 {
        ui.layout(
            &root,
            Bounds::new(0.0, 0.0, 80.0, 80.0),
            &text(),
            &Measure(1.25),
        );
        assert_eq!(ui.clips.len(), clips);
    }
}

#[test]
fn custom_owned_components_compose_through_the_public_into_element_trait() {
    struct Label(String);
    impl IntoElement for Label {
        fn into_element(self) -> Element<'static> {
            div()
                .id("component")
                .size(32.0)
                .child(self.0)
                .into_element()
        }
    }
    let root = div().child(Label("owned".into())).into_element();
    let mut ui = Ui::new();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 120.0, 80.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds("component").unwrap().width, 32.0);
}

#[test]
fn borrowed_buffer_and_canvas_descriptions_remain_frame_scoped_without_cloning_the_text() {
    let buffer = String::from("borrowed");
    let source = buffer.as_str();
    let root = div()
        .child_borrowed(source)
        .child_borrowed(canvas(Style::new().size(10.0, 10.0), move |_, _, _| {
            std::hint::black_box(source);
        }))
        .into_borrowed_element();
    let Element::Div(description) = &root else {
        panic!("div");
    };
    let Element::Text(Cow::Borrowed(value)) = &description.children[0] else {
        panic!("text should stay borrowed");
    };
    assert_eq!(value.as_ptr(), buffer.as_ptr());
    let mut ui = Ui::new();
    ui.layout(
        &root,
        Bounds::new(0.0, 0.0, 120.0, 80.0),
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.layout_stats().nodes, 4);
}

#[test]
fn div_defaults_to_gpui_block_flow_and_flex_is_explicit() {
    let make = || {
        div()
            .size_full()
            .child(div().id(1).w(20.0).h(10.0))
            .child(div().id(2).w(30.0).h(20.0))
    };
    let mut ui = Ui::new();
    let bounds = Bounds::new(0.0, 0.0, 100.0, 80.0);
    ui.layout(&make().into_element(), bounds, &text(), &Measure(1.0));
    assert_eq!(ui.bounds(1).unwrap(), Bounds::new(0.0, 0.0, 20.0, 10.0));
    assert_eq!(ui.bounds(2).unwrap(), Bounds::new(0.0, 10.0, 30.0, 20.0));
    ui.layout(
        &make().flex().into_element(),
        bounds,
        &text(),
        &Measure(1.0),
    );
    assert_eq!(ui.bounds(2).unwrap(), Bounds::new(20.0, 0.0, 30.0, 20.0));
}
