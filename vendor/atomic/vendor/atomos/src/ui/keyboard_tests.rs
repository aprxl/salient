use super::tests::{Measure, text};
use super::*;
use std::cell::{Cell, RefCell};

fn window() -> Window {
    Window::new(Bounds::new(0.0, 0.0, 160.0, 80.0), 1.0, Duration::ZERO)
}
fn down(key: &str) -> KeyDownEvent {
    KeyDownEvent {
        keystroke: Keystroke {
            key: key.into(),
            ..Keystroke::default()
        },
        is_held: false,
        prefer_character_input: false,
    }
}

#[test]
fn requested_focus_applies_before_first_paint_and_tracks_hierarchy() {
    let mut cx = App::default();
    let parent = cx.focus_handle();
    let child = cx.focus_handle();
    let mut window = window();
    window.focus(&child, &mut cx);
    let root = div().id("parent").track_focus(&parent).size_full().child(
        div()
            .id("child")
            .track_focus(&child)
            .size(32.0)
            .focus(|s| s.bg(blue())),
    );
    let mut ui = Ui::new();
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    let hit = ui
        .hits
        .iter()
        .find(|hit| hit.id == ElementId::from("child").value())
        .unwrap();
    assert_eq!(ui.focused, Some(hit.node));
    assert_eq!(ui.looks[&hit.node].background, Some(blue()));
    assert!(child.is_focused(&window));
    assert!(parent.contains_focused(&window, &cx));
    assert!(child.within_focused(&window, &mut cx));
    assert!(parent.contains(&child, &window));
    assert!(!child.contains(&parent, &window));
}

#[test]
fn key_capture_and_bubble_follow_the_focused_path_and_stop_one_event_only() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let log = Rc::new(RefCell::new(Vec::new()));
    let root_capture = log.clone();
    let root_bubble = log.clone();
    let child_capture = log.clone();
    let child_bubble = log.clone();
    let up_root = log.clone();
    let up_child = log.clone();
    let root = div()
        .size_full()
        .capture_key_down(move |_, _, _| root_capture.borrow_mut().push("root capture"))
        .on_key_down(move |_, _, _| root_bubble.borrow_mut().push("root bubble"))
        .capture_key_up(move |_, _, _| up_root.borrow_mut().push("root up"))
        .child(
            div()
                .size(32.0)
                .track_focus(&focus)
                .capture_key_down(move |_, _, _| child_capture.borrow_mut().push("child capture"))
                .on_key_down(move |event, _, cx| {
                    child_bubble.borrow_mut().push("child bubble");
                    if event.keystroke.key == "x" {
                        cx.stop_propagation();
                    }
                })
                .on_key_up(move |_, _, _| up_child.borrow_mut().push("child up")),
        );
    let mut window = window();
    window.focus(&focus, &mut cx);
    let mut ui = Ui::new();
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    assert!(ui.key_down(&down("x"), &mut window, &mut cx).handled);
    assert_eq!(
        &*log.borrow(),
        &["root capture", "child capture", "child bubble"]
    );
    log.borrow_mut().clear();
    assert!(!ui.key_down(&down("y"), &mut window, &mut cx).handled);
    assert_eq!(
        &*log.borrow(),
        &[
            "root capture",
            "child capture",
            "child bubble",
            "root bubble"
        ]
    );
    log.borrow_mut().clear();
    ui.key_up(
        &KeyUpEvent {
            keystroke: down("y").keystroke,
        },
        &mut window,
        &mut cx,
    );
    assert_eq!(&*log.borrow(), &["root up", "child up"]);
}

#[test]
fn tab_navigation_honours_indices_and_skips_non_stops_without_losing_their_position() {
    let mut cx = App::default();
    let container = cx.focus_handle();
    let a = cx.focus_handle();
    let b = cx.focus_handle();
    let skipped = cx.focus_handle();
    let root = div()
        .track_focus(&container)
        .tab_index(0)
        .tab_stop(false)
        .size_full()
        .child(div().track_focus(&a).tab_index(1).size(20.0))
        .child(div().track_focus(&b).tab_index(-1).size(20.0))
        .child(
            div()
                .track_focus(&skipped)
                .tab_index(2)
                .tab_stop(false)
                .size(20.0),
        );
    let mut window = window();
    let mut ui = Ui::new();
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    window.focus(&container, &mut cx);
    window.focus_next(&mut cx);
    assert!(a.is_focused(&window));
    assert!(window.focused(&cx).unwrap().tab_stop);
    window.focus_prev(&mut cx);
    assert!(b.is_focused(&window));
    window.focus_prev(&mut cx);
    assert!(a.is_focused(&window));
    window.blur(&mut cx);
    window.focus_next(&mut cx);
    assert!(b.is_focused(&window));
}

#[test]
fn removal_restores_a_surviving_ancestor_and_requests_its_focus_style_redraw() {
    let mut cx = App::default();
    let parent = cx.focus_handle();
    let child = cx.focus_handle();
    let make = |include| {
        div()
            .id("parent")
            .track_focus(&parent)
            .size_full()
            .focus(|s| s.bg(blue()))
            .when(include, |container| {
                container.child(div().track_focus(&child).size(20.0))
            })
    };
    let mut window = window();
    window.focus(&child, &mut cx);
    let mut ui = Ui::new();
    ui.layout_with_context(make(true), &mut window, &text(), &Measure(1.0), &mut cx);
    assert!(ui.layout_with_context(make(false), &mut window, &text(), &Measure(1.0), &mut cx));
    assert!(parent.is_focused(&window));
    ui.layout_with_context(make(false), &mut window, &text(), &Measure(1.0), &mut cx);
    let hit = ui
        .hits
        .iter()
        .find(|hit| hit.id == ElementId::from("parent").value())
        .unwrap();
    assert_eq!(ui.looks[&hit.node].background, Some(blue()));
}

#[test]
fn shared_window_contexts_route_only_to_the_focused_tree_and_unregister_on_drop() {
    let mut cx = App::default();
    let a = cx.focus_handle();
    let b = cx.focus_handle();
    let ca = Rc::new(Cell::new(0));
    let cb = Rc::new(Cell::new(0));
    let count_a = ca.clone();
    let count_b = cb.clone();
    let root_a = div()
        .track_focus(&a)
        .tab_index(0)
        .size(32.0)
        .on_key_down(move |_, _, cx| {
            count_a.set(count_a.get() + 1);
            cx.stop_propagation();
        });
    let root_b = div()
        .track_focus(&b)
        .tab_index(0)
        .size(32.0)
        .on_key_down(move |_, _, cx| {
            count_b.set(count_b.get() + 1);
            cx.stop_propagation();
        });
    let mut window = window();
    let mut fork = window.fork(window.bounds, 1.0, Duration::ZERO);
    let mut first = Ui::new();
    let mut second = Ui::new();
    first.layout_with_context(root_a, &mut window, &text(), &Measure(1.0), &mut cx);
    second.layout_with_context(root_b, &mut fork, &text(), &Measure(1.0), &mut cx);
    window.focus(&b, &mut cx);
    assert!(!first.key_down(&down("a"), &mut window, &mut cx).handled);
    assert!(second.key_down(&down("a"), &mut fork, &mut cx).handled);
    assert_eq!(ca.get(), 0);
    assert_eq!(cb.get(), 1);
    drop(second);
    assert!(window.focused(&cx).is_none());
    window.focus_next(&mut cx);
    assert!(a.is_focused(&window));
}

#[test]
fn changing_focus_during_dispatch_cancels_the_old_path_and_uses_the_new_target_next() {
    let mut cx = App::default();
    let a = cx.focus_handle();
    let b = cx.focus_handle();
    let log = Rc::new(RefCell::new(Vec::new()));
    let root_log = log.clone();
    let a_log = log.clone();
    let b_log = log.clone();
    let target = b.clone();
    let root = div()
        .size_full()
        .on_key_down(move |_, _, _| root_log.borrow_mut().push("parent"))
        .child(
            div()
                .track_focus(&a)
                .size(20.0)
                .on_key_down(move |_, window, cx| {
                    a_log.borrow_mut().push("a");
                    window.focus(&target, cx);
                }),
        )
        .child(
            div()
                .track_focus(&b)
                .size(20.0)
                .on_key_down(move |_, _, _| b_log.borrow_mut().push("b")),
        );
    let mut window = window();
    window.focus(&a, &mut cx);
    let mut ui = Ui::new();
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    assert!(ui.key_down(&down("x"), &mut window, &mut cx).handled);
    assert_eq!(&*log.borrow(), &["a"]);
    log.borrow_mut().clear();
    ui.key_down(&down("y"), &mut window, &mut cx);
    assert_eq!(&*log.borrow(), &["b", "parent"]);
}

#[test]
fn focus_registration_and_listeners_do_not_keep_removed_view_models_alive() {
    struct Field {
        focus: FocusHandle,
    }
    impl Render for Field {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .track_focus(&self.focus)
                .size(32.0)
                .on_key_down(cx.listener(|_, _, _, cx| cx.notify()))
        }
    }
    let mut cx = App::default();
    let field = cx.new(|cx| Field {
        focus: cx.focus_handle(),
    });
    let weak = field.downgrade();
    let focus = field.read(&cx).focus.clone();
    let mut window = window();
    window.focus(&focus, &mut cx);
    let mut ui = Ui::new();
    ui.layout_view(&field, &mut window, &text(), &Measure(1.0), &mut cx);
    drop(field);
    assert!(weak.upgrade().is_none());
    ui.clear();
    assert!(window.focused(&cx).is_none());
}

#[test]
fn implicit_focusable_controls_and_legacy_ids_share_the_window_focus_state() {
    let mut cx = App::default();
    let mut window = window();
    let mut ui = Ui::new();
    let make = || {
        div().size_full().child(
            div()
                .id("field")
                .focusable()
                .tab_index(0)
                .size(32.0)
                .focus(|s| s.bg(blue())),
        )
    };
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    window.focus_next(&mut cx);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    let focused = window.focused(&cx).unwrap();
    ui.focus(None, Duration::ZERO);
    assert!(window.focused(&cx).is_none());
    ui.focus(Some(ElementId::from("field").value()), Duration::ZERO);
    assert_eq!(window.focused(&cx).unwrap(), focused);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    let hit = ui
        .hits
        .iter()
        .find(|hit| hit.id == ElementId::from("field").value())
        .unwrap();
    assert_eq!(ui.looks[&hit.node].background, Some(blue()));
}

#[test]
fn keyboard_dispatch_preserves_repeat_character_preference_and_modifier_payloads() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let received = Rc::new(RefCell::new(None));
    let sink = received.clone();
    let root = div()
        .track_focus(&focus)
        .size(32.0)
        .on_key_down(move |event, _, _| *sink.borrow_mut() = Some(event.clone()));
    let mut window = window();
    window.focus(&focus, &mut cx);
    let mut ui = Ui::new();
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    let event = KeyDownEvent {
        keystroke: Keystroke {
            key: "a".into(),
            key_char: Some("á".into()),
            modifiers: Modifiers {
                control: true,
                alt: true,
                ..Default::default()
            },
        },
        is_held: true,
        prefer_character_input: true,
    };
    ui.key_down(&event, &mut window, &mut cx);
    assert_eq!(received.borrow().as_ref(), Some(&event));
}

#[test]
fn pending_pointer_handlers_can_change_the_keyboard_target_before_key_delivery() {
    let mut cx = App::default();
    let a = cx.focus_handle();
    let b = cx.focus_handle();
    let ca = Rc::new(Cell::new(0));
    let cb = Rc::new(Cell::new(0));
    let a_count = ca.clone();
    let b_count = cb.clone();
    let target = b.clone();
    let root = div()
        .size_full()
        .child(
            div()
                .track_focus(&a)
                .size(32.0)
                .on_click(move |_, window, cx| window.focus(&target, cx))
                .on_key_down(move |_, _, _| a_count.set(a_count.get() + 1)),
        )
        .child(
            div()
                .track_focus(&b)
                .size(32.0)
                .on_key_down(move |_, _, _| b_count.set(b_count.get() + 1)),
        );
    let mut window = window();
    let mut ui = Ui::new();
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.key_down(&down("x"), &mut window, &mut cx);
    assert_eq!(ca.get(), 0);
    assert_eq!(cb.get(), 1);
}

#[test]
fn in_focus_follows_current_ancestry_across_child_views_without_a_stale_frame() {
    struct Field {
        focus: FocusHandle,
    }
    impl Render for Field {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .id("field")
                .track_focus(&self.focus)
                .size(20.0)
                .bg(white())
                .in_focus(|s| s.bg(blue()))
                .focus(|s| s.bg(yellow()))
        }
    }
    let mut cx = App::default();
    let parent = cx.focus_handle();
    let child = cx.new(|cx| Field {
        focus: cx.focus_handle(),
    });
    let make = |inside| {
        div()
            .flex()
            .size_full()
            .child(
                div()
                    .id("parent")
                    .track_focus(&parent)
                    .w(80.0)
                    .h_full()
                    .bg(white())
                    .in_focus(|s| s.bg(green()))
                    .focus(|s| s.bg(red()))
                    .when(inside, |d| d.child(child.clone()))
                    .child(
                        div()
                            .id("untracked")
                            .size(12.0)
                            .bg(white())
                            .in_focus(|s| s.bg(black())),
                    ),
            )
            .child(
                div()
                    .id("outside")
                    .w(80.0)
                    .h_full()
                    .when(!inside, |d| d.child(child.clone())),
            )
    };
    let color = |ui: &Ui, id: &str| {
        let hit = ui
            .hits
            .iter()
            .find(|h| h.id == ElementId::from(id).value())
            .unwrap();
        ui.looks[&hit.node].background.clone()
    };
    let mut window = window();
    let mut ui = Ui::new();
    window.focus(&parent, &mut cx);
    ui.layout_with_context(make(true), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(color(&ui, "field"), Some(blue()));
    assert_eq!(
        color(&ui, "parent"),
        Some(red()),
        "exact focus overrides in-focus"
    );
    assert_eq!(
        color(&ui, "untracked"),
        Some(white()),
        "in-focus requires focusability"
    );
    ui.layout_with_context(make(false), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(
        color(&ui, "field"),
        Some(white()),
        "reparenting uses this declaration's ancestry"
    );
    ui.layout_with_context(make(true), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(color(&ui, "field"), Some(blue()));
    let child_focus = child.read(&cx).focus.clone();
    window.focus(&child_focus, &mut cx);
    ui.layout_with_context(make(true), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(color(&ui, "field"), Some(yellow()));
    assert_eq!(
        color(&ui, "parent"),
        Some(white()),
        "in-focus is within-focused, not contains-focused"
    );
}

#[test]
fn keyboard_focus_visible_and_hover_follow_shared_modality_without_layout_churn() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let make = || {
        div()
            .id("field")
            .track_focus(&focus)
            .size(32.0)
            .bg(white())
            .in_focus(|s| s.bg(red()))
            .focus(|s| s.bg(green()))
            .focus_visible(|s| s.bg(blue()))
            .hover(|s| s.bg(yellow()))
            .active(|s| s.bg(black()))
    };
    let color = |ui: &Ui| {
        let hit = ui
            .hits
            .iter()
            .find(|h| h.id == ElementId::from("field").value())
            .unwrap();
        ui.looks[&hit.node].background.clone()
    };
    let mut window = window();
    let mut ui = Ui::new();
    window.focus(&focus, &mut cx);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(color(&ui), Some(green()));
    let solves = ui.layout_stats().solves;
    ui.pointer_move(Some((8.0, 8.0)), Duration::ZERO);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(color(&ui), Some(yellow()));
    assert!(ui.key_down(&down("x"), &mut window, &mut cx).redraw);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert!(window.last_input_was_keyboard());
    assert_eq!(
        color(&ui),
        Some(blue()),
        "a stationary pointer must not cover keyboard focus"
    );
    ui.pointer_move(Some((8.0, 8.0)), Duration::ZERO);
    assert!(
        window.last_input_was_keyboard(),
        "a geometry re-hit is not mouse input"
    );
    ui.responses().for_each(drop);
    ui.pointer_move(Some((9.0, 8.0)), Duration::ZERO);
    assert_eq!(
        ui.responses().count(),
        0,
        "the pointer remains in the same hit path"
    );
    assert!(
        ui.dispatch_events(&mut window, &mut cx),
        "modality alone invalidates focus-visible paint"
    );
    assert!(
        !ui.dispatch_events(&mut window, &mut cx),
        "invalidation is consumed once"
    );
    ui.pointer_down(Duration::ZERO);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(color(&ui), Some(black()), "active refines last");
    ui.pointer_up(Duration::ZERO);
    ui.key_up(
        &KeyUpEvent {
            keystroke: down("x").keystroke,
        },
        &mut window,
        &mut cx,
    );
    assert!(window.last_input_was_keyboard());
    let mut other = Ui::new();
    let mut context = window.fork(window.bounds, 1.0, Duration::ZERO);
    other.layout_with_context(
        div().size_full(),
        &mut context,
        &text(),
        &Measure(1.0),
        &mut cx,
    );
    other.pointer_move(Some((90.0, 20.0)), Duration::ZERO);
    assert!(!window.last_input_was_keyboard());
    assert!(focus.is_focused(&window));
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(color(&ui), Some(yellow()));
    assert_eq!(
        ui.layout_stats().solves,
        solves,
        "colour refinements do not re-solve layout"
    );
}

#[test]
fn in_focus_can_refine_layout_and_implicit_focusable_descendants_on_first_paint() {
    let mut cx = App::default();
    let parent = cx.focus_handle();
    let make = || {
        div().track_focus(&parent).size_full().child(
            div()
                .id("child")
                .focusable()
                .size(40.0)
                .in_focus(|s| s.p(8.0))
                .child(div().id("leaf").size_full()),
        )
    };
    let mut window = window();
    let mut ui = Ui::new();
    window.focus(&parent, &mut cx);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(ui.bounds("leaf"), Some(Bounds::new(8.0, 8.0, 24.0, 24.0)));
    window.blur(&mut cx);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(ui.bounds("leaf"), Some(Bounds::new(0.0, 0.0, 40.0, 40.0)));
    window.focus_next(&mut cx);
    assert!(window.last_input_was_keyboard());
}
