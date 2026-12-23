use super::tests::{Measure, text};
use super::*;
use std::cell::Cell;

struct Counter {
    value: usize,
    renders: Rc<Cell<usize>>,
}
impl Render for Counter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders.set(self.renders.get() + 1);
        div()
            .id("button")
            .size(32.0)
            .hover(|s| s.bg(blue()))
            .focus(|s| s.border_color(red()))
            .on_event(
                Event::Hover,
                Effect::default().opacity(0.5),
                Transition::default().duration(Duration::ZERO),
            )
            .on_event(
                Event::Leave,
                Effect::default(),
                Transition::default().duration(Duration::ZERO),
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.value += 1;
                cx.notify();
            }))
            .child(self.value.to_string())
    }
}
struct Row {
    children: Vec<Entity<Counter>>,
    clicks: usize,
}
impl Render for Row {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .id("row")
            .w(120.0)
            .h(40.0)
            .items_start()
            .gap_2()
            .on_click(cx.listener(|this, _, _, _| this.clicks += 1))
            .children(self.children.clone())
    }
}
fn window() -> Window {
    Window::new(Bounds::new(0.0, 0.0, 120.0, 80.0), 1.0, Duration::ZERO)
}
fn counter(cx: &mut App) -> Entity<Counter> {
    cx.new(|_| Counter {
        value: 0,
        renders: Rc::new(Cell::new(0)),
    })
}
fn node(ui: &Ui, view: &Entity<Counter>) -> NodeId {
    ui.hits
        .iter()
        .find(|hit| {
            hit.view == Some(view.entity_id()) && hit.id == ElementId::from("button").value()
        })
        .unwrap()
        .node
}

#[test]
fn children_render_once_and_keep_independent_state_without_extra_layout_boxes() {
    let mut cx = App::default();
    let a = counter(&mut cx);
    let b = counter(&mut cx);
    let row = cx.new(|_| Row {
        children: vec![a.clone(), b.clone()],
        clicks: 0,
    });
    let mut ui = Ui::new();
    let mut window = window();
    ui.layout_view(&row, &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(
        ui.layout_stats().nodes,
        6,
        "storage root, row, two child roots and two text leaves"
    );
    assert_eq!(
        ui.bounds_in(&a, "button").unwrap(),
        Bounds::new(0.0, 0.0, 32.0, 32.0)
    );
    assert_eq!(
        ui.bounds_in(&b, "button").unwrap(),
        Bounds::new(40.0, 0.0, 32.0, 32.0)
    );
    assert_eq!(a.read(&cx).renders.get(), 1);
    assert_eq!(b.read(&cx).renders.get(), 1);
    let original = node(&ui, &a);
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    assert!(ui.layout_view(&row, &mut window, &text(), &Measure(1.0), &mut cx));
    assert_eq!(a.read(&cx).value, 1);
    assert_eq!(b.read(&cx).value, 0);
    assert_eq!(
        row.read(&cx).clicks,
        1,
        "clicks bubble across a view boundary"
    );
    assert_eq!(a.read(&cx).renders.get(), 2);
    assert_eq!(b.read(&cx).renders.get(), 2);
    ui.focus_in(&a, "button", Duration::ZERO);
    row.update(&mut cx, |row, _| row.children.swap(0, 1));
    ui.layout_view(&row, &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(
        node(&ui, &a),
        original,
        "reordering follows entity identity rather than position"
    );
    assert_eq!(ui.focused, Some(original));
    assert_eq!(ui.bounds_in(&a, "button").unwrap().x, 40.0);
    assert_eq!(ui.bounds_in(&b, "button").unwrap().x, 0.0);
    assert_eq!(
        ui.motions[&original].sample(Duration::ZERO, false).opacity,
        1.0
    );
}

#[test]
fn a_stationary_pointer_cannot_click_a_child_that_moved_away() {
    let mut cx = App::default();
    let a = counter(&mut cx);
    let b = counter(&mut cx);
    let row = cx.new(|_| Row {
        children: vec![a.clone(), b.clone()],
        clicks: 0,
    });
    let mut ui = Ui::new();
    let mut window = window();
    ui.layout_view(&row, &mut window, &text(), &Measure(1.0), &mut cx);
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    row.update(&mut cx, |row, _| row.children.swap(0, 1));
    ui.layout_view(&row, &mut window, &text(), &Measure(1.0), &mut cx);
    ui.pointer_up(Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(a.read(&cx).value, 0);
    assert_eq!(b.read(&cx).value, 0, "a release over B did not start on B");
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(b.read(&cx).value, 1);
}

#[test]
fn removing_a_child_releases_its_model_and_replacement_does_not_inherit_capture() {
    let mut cx = App::default();
    let a = counter(&mut cx);
    let weak = a.downgrade();
    let original_id = a.entity_id();
    let row = cx.new(|_| Row {
        children: vec![a],
        clicks: 0,
    });
    let mut ui = Ui::new();
    let mut window = window();
    ui.layout_view(&row, &mut window, &text(), &Measure(1.0), &mut cx);
    ui.pointer_move(Some((5.0, 5.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    row.update(&mut cx, |row, _| row.children.clear());
    assert!(
        weak.upgrade().is_none(),
        "retained layout and listener data do not own removed child models"
    );
    let replacement = counter(&mut cx);
    assert_ne!(replacement.entity_id(), original_id);
    row.update(&mut cx, |row, _| row.children.push(replacement.clone()));
    ui.layout_view(&row, &mut window, &text(), &Measure(1.0), &mut cx);
    ui.pointer_up(Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(replacement.read(&cx).value, 0);
}

#[test]
fn erased_child_views_preserve_type_and_entity_identity() {
    let mut cx = App::default();
    let child = counter(&mut cx);
    let erased = AnyView::from(child.clone());
    assert_eq!(erased.entity_id(), child.entity_id());
    let erased = erased.downcast::<()>().err().expect("wrong type must fail");
    let typed = erased
        .downcast::<Counter>()
        .ok()
        .expect("correct type must succeed");
    typed.update(&mut cx, |model, _| model.value = 7);
    assert_eq!(child.read(&cx).value, 7, "downcasting does not clone state");
    let mut ui = Ui::new();
    let mut window = window();
    let root = div().child(AnyView::from(child.clone()));
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(ui.bounds_in(&child, "button").unwrap().width, 32.0);
}

#[test]
fn text_and_canvas_child_roots_and_hidden_views_keep_traversal_indices_aligned() {
    struct Label;
    impl Render for Label {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            "xx"
        }
    }
    struct Canvas;
    impl Render for Canvas {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            canvas(Style::new().size(20.0, 20.0), |_, _, _| {})
        }
    }
    let mut cx = App::default();
    let label = cx.new(|_| Label);
    let canvas = cx.new(|_| Canvas);
    let mut window = window();
    let mut ui = Ui::new();
    let root = div()
        .flex()
        .size_full()
        .items_start()
        .child(label.clone())
        .child(canvas.clone())
        .child(div().id("after").size(10.0));
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(ui.bounds("after").unwrap().x, 36.0);
    let root = div()
        .flex()
        .size_full()
        .items_start()
        .child(div().hidden().child(label).child(canvas))
        .child(div().id("after").size(10.0));
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(ui.bounds("after").unwrap().x, 0.0);
}

#[test]
fn recursive_child_view_graphs_fail_with_a_specific_error_and_release_the_borrow() {
    struct Recursive {
        child: Option<Entity<Recursive>>,
    }
    impl Render for Recursive {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().when_some(self.child.clone(), |div, child| div.child(child))
        }
    }
    let mut cx = App::default();
    let view = cx.new(|_| Recursive { child: None });
    view.update(&mut cx, |model, cx| model.child = Some(cx.entity()));
    let mut ui = Ui::new();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ui.layout_view(&view, &mut window(), &text(), &Measure(1.0), &mut cx);
    }));
    view.update(&mut cx, |model, _| model.child = None);
    let error = result.expect_err("a recursive view tree must be rejected");
    let message = error
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| error.downcast_ref::<&str>().copied())
        .unwrap_or("");
    assert!(
        message.contains("contains itself or one of its ancestors"),
        "{message}"
    );
}

#[test]
fn scoped_focus_and_manual_events_distinguish_identical_element_names() {
    let mut cx = App::default();
    let a = counter(&mut cx);
    let b = counter(&mut cx);
    let row = cx.new(|_| Row {
        children: vec![a.clone(), b.clone()],
        clicks: 0,
    });
    let mut ui = Ui::new();
    let mut window = window();
    ui.layout_view(&row, &mut window, &text(), &Measure(1.0), &mut cx);
    ui.focus_in(&b, "button", Duration::ZERO);
    assert_eq!(ui.focused, Some(node(&ui, &b)));
    ui.responses().for_each(drop);
    ui.trigger_in(&a, "button", Event::Click, Duration::ZERO);
    let event = ui
        .responses()
        .find(|event| event.event == Event::Click)
        .unwrap();
    assert!(event.is_in(&a, "button"));
    assert!(!event.is_in(&b, "button"));
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(a.read(&cx).value, 1);
    assert_eq!(b.read(&cx).value, 0);
}

#[test]
fn the_supplied_gpui_render_signature_needs_no_extra_lifetime_syntax() {
    use crate::ui as gpui;
    struct HelloWorld {
        text: String,
    }
    impl Render for HelloWorld {
        fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
            div()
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
                .child(format!("Hello, {}!", &self.text))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(div().size_8().bg(gpui::red()))
                        .child(div().size_8().bg(gpui::green()))
                        .child(div().size_8().bg(gpui::blue()))
                        .child(div().size_8().bg(gpui::yellow()))
                        .child(div().size_8().bg(gpui::black()))
                        .child(div().size_8().bg(gpui::white())),
                )
        }
    }
    let mut cx = App::default();
    let view = cx.new(|_| HelloWorld {
        text: "Puppy".into(),
    });
    let mut ui = Ui::new();
    let mut window = window();
    window.bounds = Bounds::new(0.0, 0.0, 600.0, 600.0);
    ui.layout_view(&view, &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(ui.layout_stats().nodes, 10);
    assert_eq!(ui.layout.rect(ui.nodes[0]).size(), (500.0, 500.0));
}
