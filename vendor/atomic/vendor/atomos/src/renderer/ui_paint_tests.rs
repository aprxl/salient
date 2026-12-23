//! Explicit GPU gates for the fluent frontend. These tests never silently pass
//! without an adapter: run with --ignored on a machine with a GPU.
use super::test_support::Scene;
use crate::ui::{self, prelude::*};
use std::time::Duration;

fn near(actual: [u8; 4], expected: [u8; 4]) {
    for channel in 0..4 {
        assert!(
            actual[channel].abs_diff(expected[channel]) <= 2,
            "{actual:?} != {expected:?}"
        );
    }
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn fluent_borders_padding_and_rounded_clips_are_crisp_at_fractional_dpi() {
    let mut scene = Scene::new((128, 96)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    let mut ui = ui::Ui::new();
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        scene.frame(scale); // Publish the actual scale before layout and paint.
        layer.clear();
        let root = ui::div()
            .id(1)
            .size(32.0)
            .p(3.0)
            .bg(ui::white())
            .border_1()
            .border_color(ui::blue())
            .rounded(4.0)
            .overflow_hidden()
            .child(ui::div().id(2).size_full().bg(ui::red()));
        ui.draw(
            root,
            ui::Bounds::new(0.0, 0.0, 64.0, 64.0),
            ui::TextStyle::default(),
            &layer,
            Duration::ZERO,
        );
        scene.frame(scale);
        let px = |value: f32| (value * scale).floor() as u32;
        near(scene.pixel(px(16.0), 0), [0, 0, 255, 255]);
        near(scene.pixel(px(2.0), px(16.0)), [255, 255, 255, 255]);
        near(scene.pixel(px(8.0), px(16.0)), [255, 0, 0, 255]);
        near(scene.pixel(0, 0), [0, 0, 0, 255]);
        near(scene.pixel(px(32.0) + 1, px(16.0)), [0, 0, 0, 255]);
        let child = ui.bounds(2).unwrap();
        for edge in [child.x, child.y, child.right(), child.bottom()] {
            assert!((edge * scale - (edge * scale).round()).abs() < 0.001);
        }
    }
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn listeners_update_the_rendered_view_and_paint_only_styles_keep_layout_cached() {
    struct Button {
        clicked: bool,
        entered: usize,
    }
    impl ui::Render for Button {
        fn render(
            &mut self,
            _: &mut ui::Window,
            cx: &mut ui::Context<Self>,
        ) -> impl ui::IntoElement {
            ui::div()
                .id("button")
                .size(32.0)
                .bg(if self.clicked {
                    ui::yellow()
                } else {
                    ui::red()
                })
                .hover(|s| s.bg(ui::blue()))
                .active(|s| s.bg(ui::green()))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clicked = true;
                    cx.notify();
                }))
                .listen(
                    ui::Event::Enter,
                    cx.listener(|this, _, _, cx| {
                        this.entered += 1;
                        cx.notify();
                    }),
                )
        }
    }
    let mut scene = Scene::new((64, 64)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    let mut ui = ui::Ui::new();
    let mut cx = ui::App::default();
    let view = cx.new(|_| Button {
        clicked: false,
        entered: 0,
    });
    let mut window = ui::Window::new(ui::Bounds::new(0.0, 0.0, 64.0, 64.0), 1.25, Duration::ZERO);
    scene.frame(1.25);
    let draw = |ui: &mut ui::Ui, scene: &mut Scene, window: &mut ui::Window, cx: &mut ui::App| {
        layer.clear();
        ui.draw_view(&view, window, ui::TextStyle::default(), &layer, cx);
        scene.frame(1.25);
    };
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    assert_eq!(
        view.read(&cx).entered,
        1,
        "entry dispatch happens after releasing the render borrow"
    );
    near(scene.pixel(10, 10), [255, 0, 0, 255]);
    let solves = ui.layout_stats().solves;
    ui.pointer_move(Some((8.0, 8.0)), Duration::ZERO);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(10, 10), [0, 0, 255, 255]);
    ui.pointer_down(Duration::ZERO);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(10, 10), [0, 128, 0, 255]);
    ui.pointer_up(Duration::ZERO);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    assert!(view.read(&cx).clicked);
    near(scene.pixel(10, 10), [0, 0, 255, 255]);
    ui.pointer_move(None, Duration::ZERO);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(10, 10), [255, 255, 0, 255]);
    assert_eq!(ui.layout_stats().solves, solves);
    assert_eq!(view.read(&cx).entered, 1);
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn nested_child_views_paint_without_extra_boxes_and_keep_identity_when_reordered() {
    struct Tile {
        color: super::Color,
        clicked: bool,
    }
    impl ui::Render for Tile {
        fn render(
            &mut self,
            _: &mut ui::Window,
            cx: &mut ui::Context<Self>,
        ) -> impl ui::IntoElement {
            ui::div()
                .id("tile")
                .size(16.0)
                .flex_shrink_0()
                .bg(if self.clicked {
                    ui::yellow()
                } else {
                    self.color.clone()
                })
                .on_click(cx.listener(|this, _, _, cx| {
                    this.clicked = true;
                    cx.notify();
                }))
        }
    }
    struct Pair {
        children: Vec<ui::Entity<Tile>>,
    }
    impl ui::Render for Pair {
        fn render(
            &mut self,
            _: &mut ui::Window,
            _: &mut ui::Context<Self>,
        ) -> impl ui::IntoElement {
            ui::div()
                .flex()
                .w(48.0)
                .h(24.0)
                .p(2.0)
                .gap(4.0)
                .items_start()
                .border_1()
                .border_color(ui::blue())
                .bg(ui::white())
                .rounded(4.0)
                .overflow_hidden()
                .children(self.children.clone())
        }
    }
    let mut scene = Scene::new((80, 64)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    let mut cx = ui::App::default();
    let a = cx.new(|_| Tile {
        color: ui::red(),
        clicked: false,
    });
    let b = cx.new(|_| Tile {
        color: ui::green(),
        clicked: false,
    });
    let pair = cx.new(|_| Pair {
        children: vec![a.clone(), b.clone()],
    });
    let mut ui = ui::Ui::new();
    let mut window = ui::Window::new(ui::Bounds::new(0.0, 0.0, 48.0, 40.0), 1.5, Duration::ZERO);
    scene.frame(1.5);
    let draw = |ui: &mut ui::Ui, scene: &mut Scene, window: &mut ui::Window, cx: &mut ui::App| {
        layer.clear();
        ui.draw_view(&pair, window, ui::TextStyle::default(), &layer, cx);
        scene.frame(1.5);
    };
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(9, 12), [255, 0, 0, 255]);
    near(scene.pixel(42, 12), [0, 128, 0, 255]);
    near(scene.pixel(0, 0), [0, 0, 0, 255]);
    assert_eq!(ui.bounds_in(&a, "tile").unwrap().x, 10.0 / 3.0);
    ui.pointer_move(Some((6.0, 8.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(9, 12), [255, 255, 0, 255]);
    assert!(a.read(&cx).clicked);
    ui.pointer_down(Duration::ZERO);
    pair.update(&mut cx, |pair, _| pair.children.swap(0, 1));
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    ui.pointer_up(Duration::ZERO);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(9, 12), [0, 128, 0, 255]);
    near(scene.pixel(42, 12), [255, 255, 0, 255]);
    assert!(
        !b.read(&cx).clicked,
        "reordering under a held pointer must not click a replacement target"
    );
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn logical_focus_and_key_listeners_update_pixels_without_new_layout_solves() {
    struct Form {
        a: ui::FocusHandle,
        b: ui::FocusHandle,
        typed: usize,
    }
    impl ui::Render for Form {
        fn render(
            &mut self,
            _: &mut ui::Window,
            cx: &mut ui::Context<Self>,
        ) -> impl ui::IntoElement {
            ui::div()
                .flex()
                .size_full()
                .gap(4.0)
                .items_start()
                .child(
                    ui::div()
                        .track_focus(&self.a)
                        .size(20.0)
                        .border_1()
                        .border_color(ui::white())
                        .bg(if self.typed == 0 {
                            ui::red()
                        } else {
                            ui::yellow()
                        })
                        .focus(|style| style.border_color(ui::blue()))
                        .on_key_down(cx.listener(|this, _, _, cx| {
                            this.typed += 1;
                            cx.notify();
                            cx.stop_propagation();
                        })),
                )
                .child(
                    ui::div()
                        .track_focus(&self.b)
                        .size(20.0)
                        .border_1()
                        .border_color(ui::white())
                        .bg(ui::green())
                        .focus(|style| style.border_color(ui::blue()))
                        .on_key_down(cx.listener(|this, _, _, cx| {
                            this.typed += 10;
                            cx.notify();
                            cx.stop_propagation();
                        })),
                )
        }
    }
    let mut scene = Scene::new((64, 48)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    let mut ui = ui::Ui::new();
    let mut cx = ui::App::default();
    let form = cx.new(|cx| Form {
        a: cx.focus_handle(),
        b: cx.focus_handle(),
        typed: 0,
    });
    let a = form.read(&cx).a.clone();
    let b = form.read(&cx).b.clone();
    let mut window = ui::Window::new(ui::Bounds::new(0.0, 0.0, 48.0, 32.0), 1.25, Duration::ZERO);
    window.focus(&a, &mut cx);
    scene.frame(1.25);
    let draw = |ui: &mut ui::Ui, scene: &mut Scene, window: &mut ui::Window, cx: &mut ui::App| {
        layer.clear();
        ui.draw_view(&form, window, ui::TextStyle::default(), &layer, cx);
        scene.frame(1.25);
    };
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(12, 0), [0, 0, 255, 255]);
    near(scene.pixel(42, 0), [255, 255, 255, 255]);
    let solves = ui.layout_stats().solves;
    let event = ui::KeyDownEvent {
        keystroke: ui::Keystroke {
            key: "x".into(),
            ..Default::default()
        },
        is_held: false,
        prefer_character_input: false,
    };
    assert!(ui.key_down(&event, &mut window, &mut cx).handled);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(12, 12), [255, 255, 0, 255]);
    assert_eq!(form.read(&cx).typed, 1);
    window.focus(&b, &mut cx);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(12, 0), [255, 255, 255, 255]);
    near(scene.pixel(42, 0), [0, 0, 255, 255]);
    assert!(ui.key_down(&event, &mut window, &mut cx).handled);
    assert_eq!(form.read(&cx).typed, 11);
    assert_eq!(ui.layout_stats().solves, solves);
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn focused_region_and_keyboard_ring_paint_crisp_without_extra_solves() {
    let mut scene = Scene::new((96, 64)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    let mut cx = ui::App::default();
    let parent = cx.focus_handle();
    let child = cx.focus_handle();
    let make = || {
        ui::div().track_focus(&parent).size_full().p(4.0).child(
            ui::div()
                .track_focus(&child)
                .size(24.0)
                .border(2.0)
                .border_color(ui::white())
                .bg(ui::red())
                .in_focus(|s| s.bg(ui::green()))
                .focus_visible(|s| s.border_color(ui::blue())),
        )
    };
    let mut ui = ui::Ui::new();
    let mut window = ui::Window::new(ui::Bounds::new(0.0, 0.0, 48.0, 32.0), 1.5, Duration::ZERO);
    window.focus(&parent, &mut cx);
    scene.frame(1.5);
    let draw = |ui: &mut ui::Ui, scene: &mut Scene, window: &mut ui::Window, cx: &mut ui::App| {
        layer.clear();
        ui.draw_with_context(make(), ui::TextStyle::default(), &layer, window, cx);
        scene.frame(1.5);
    };
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(20, 20), [0, 128, 0, 255]);
    near(scene.pixel(20, 6), [255, 255, 255, 255]);
    let solves = ui.layout_stats().solves;
    window.focus(&child, &mut cx);
    ui.key_down(
        &ui::KeyDownEvent {
            keystroke: ui::Keystroke {
                key: "x".into(),
                ..Default::default()
            },
            is_held: false,
            prefer_character_input: false,
        },
        &mut window,
        &mut cx,
    );
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(20, 6), [0, 0, 255, 255]);
    near(scene.pixel(20, 8), [0, 0, 255, 255]);
    near(scene.pixel(20, 9), [0, 128, 0, 255]);
    ui.pointer_move(Some((40.0, 30.0)), Duration::ZERO);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(20, 6), [255, 255, 255, 255]);
    assert_eq!(ui.layout_stats().solves, solves);
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn keyboard_and_mouse_activation_share_the_live_click_handler_and_cached_layout() {
    struct Button {
        focus: ui::FocusHandle,
        clicks: usize,
        keyboard: bool,
    }
    impl ui::Render for Button {
        fn render(
            &mut self,
            _: &mut ui::Window,
            cx: &mut ui::Context<Self>,
        ) -> impl ui::IntoElement {
            ui::div()
                .track_focus(&self.focus)
                .size(24.0)
                .border(0.8)
                .border_color(ui::white())
                .focus_visible(|s| s.border_color(ui::blue()))
                .bg(if self.clicks % 2 == 0 {
                    ui::red()
                } else {
                    ui::yellow()
                })
                .on_click(cx.listener(|this, event: &ui::ClickEvent, _, cx| {
                    this.clicks += 1;
                    this.keyboard = event.is_keyboard();
                    cx.notify();
                }))
        }
    }
    let mut scene = Scene::new((64, 48)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    let mut cx = ui::App::default();
    let mut ui = ui::Ui::new();
    let view = cx.new(|cx| Button {
        focus: cx.focus_handle(),
        clicks: 0,
        keyboard: false,
    });
    let mut window = ui::Window::new(ui::Bounds::new(0.0, 0.0, 48.0, 32.0), 1.25, Duration::ZERO);
    let focus = view.read(&cx).focus.clone();
    window.focus(&focus, &mut cx);
    scene.frame(1.25);
    let draw = |ui: &mut ui::Ui, scene: &mut Scene, window: &mut ui::Window, cx: &mut ui::App| {
        layer.clear();
        ui.draw_view(&view, window, ui::TextStyle::default(), &layer, cx);
        scene.frame(1.25);
    };
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    let solves = ui.layout_stats().solves;
    let key = ui::Keystroke {
        key: "enter".into(),
        ..Default::default()
    };
    ui.key_down(
        &ui::KeyDownEvent {
            keystroke: key.clone(),
            is_held: false,
            prefer_character_input: false,
        },
        &mut window,
        &mut cx,
    );
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(15, 0), [0, 0, 255, 255]);
    near(scene.pixel(15, 15), [255, 0, 0, 255]);
    assert_eq!(view.read(&cx).clicks, 0);
    ui.key_up(&ui::KeyUpEvent { keystroke: key }, &mut window, &mut cx);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(15, 15), [255, 255, 0, 255]);
    assert!(view.read(&cx).keyboard);
    ui.pointer_move(Some((8.0, 8.0)), Duration::ZERO);
    ui.pointer_down(Duration::ZERO);
    ui.pointer_up(Duration::ZERO);
    draw(&mut ui, &mut scene, &mut window, &mut cx);
    near(scene.pixel(15, 0), [255, 255, 255, 255]);
    near(scene.pixel(15, 15), [255, 0, 0, 255]);
    assert_eq!(view.read(&cx).clicks, 2);
    assert!(!view.read(&cx).keyboard);
    assert_eq!(ui.layout_stats().solves, solves);
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn reverse_wrapped_tiles_share_crisp_box_edges_and_click_geometry_at_fractional_dpi() {
    let mut scene = Scene::new((160, 128)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    let mut ui = ui::Ui::new();
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        scene.frame(scale);
        layer.clear();
        let root = ui::div()
            .flex()
            .flex_row_reverse()
            .flex_wrap_reverse()
            .content_start()
            .items_start()
            .w(64.0)
            .h(48.0)
            .p(2.0)
            .gap(4.0)
            .border(1.0 / scale)
            .border_color(ui::blue())
            .bg(ui::white())
            .child(
                ui::div()
                    .id("red")
                    .w(24.0)
                    .h(12.0)
                    .flex_none()
                    .bg(ui::red())
                    .on_action(1),
            )
            .child(
                ui::div()
                    .id("green")
                    .w(24.0)
                    .h(12.0)
                    .flex_none()
                    .bg(ui::green())
                    .on_action(2),
            )
            .child(
                ui::div()
                    .id("yellow")
                    .w(24.0)
                    .h(12.0)
                    .flex_none()
                    .bg(ui::yellow())
                    .on_action(3),
            );
        ui.draw(
            root,
            ui::Bounds::new(0.0, 0.0, 64.0, 48.0),
            ui::TextStyle::default(),
            &layer,
            Duration::ZERO,
        );
        scene.frame(scale);
        let pixel = |x: f32, y: f32| ((x * scale).floor() as u32, (y * scale).floor() as u32);
        let (x, y) = pixel(49.0, 39.0);
        near(scene.pixel(x, y), [255, 0, 0, 255]);
        let (x, y) = pixel(21.0, 39.0);
        near(scene.pixel(x, y), [0, 128, 0, 255]);
        let (x, y) = pixel(49.0, 23.0);
        near(scene.pixel(x, y), [255, 255, 0, 255]);
        let (x, y) = pixel(32.0, 0.0);
        near(scene.pixel(x, y), [0, 0, 255, 255]);
        let (x, y) = pixel(32.0, 1.0 / scale);
        near(scene.pixel(x, y), [255, 255, 255, 255]);
        ui.responses().for_each(drop);
        for (point, action) in [((49.0, 39.0), 1), ((21.0, 39.0), 2), ((49.0, 23.0), 3)] {
            ui.pointer_move(Some(point), Duration::ZERO);
            ui.pointer_down(Duration::ZERO);
            ui.pointer_up(Duration::ZERO);
            assert!(
                ui.responses()
                    .any(|response| response.event == ui::Event::Click
                        && response.action == Some(action))
            );
        }
    }
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn rounded_borders_do_not_paint_outside_the_background_curve() {
    let mut scene = Scene::new((80, 80)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    scene.frame(1.0);
    layer.clear();
    let mut ui = ui::Ui::new();
    ui.draw(
        ui::div()
            .size(64.0)
            .bg(ui::white())
            .border(2.0)
            .border_color(ui::blue())
            .rounded(24.0)
            .overflow_hidden(),
        ui::Bounds::new(0.0, 0.0, 64.0, 64.0),
        ui::TextStyle::default(),
        &layer,
        Duration::ZERO,
    );
    scene.frame(1.0);
    near(scene.pixel(5, 7), [0, 0, 0, 255]);
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn subpixel_border_uses_the_solved_inner_edge_instead_of_rounding_its_width_alone() {
    let mut scene = Scene::new((64, 64)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    scene.frame(1.25);
    layer.clear();
    let mut ui = ui::Ui::new();
    ui.draw(
        ui::div()
            .size(32.0)
            .bg(ui::white())
            .border(0.3)
            .border_color(ui::blue())
            .child(ui::div().size_full().bg(ui::red())),
        ui::Bounds::new(0.3, 0.3, 32.0, 32.0),
        ui::TextStyle::default(),
        &layer,
        Duration::ZERO,
    );
    scene.frame(1.25);
    near(scene.pixel(0, 10), [0, 0, 255, 255]);
    near(scene.pixel(1, 10), [255, 0, 0, 255]);
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn a_child_cannot_cover_its_parents_border() {
    let mut scene = Scene::new((48, 48)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    scene.frame(1.0);
    layer.clear();
    let mut ui = ui::Ui::new();
    ui.draw(
        ui::div()
            .size(32.0)
            .border(2.0)
            .border_color(ui::blue())
            .bg(ui::white())
            .child(
                ui::div()
                    .absolute()
                    .left(-2.0)
                    .top(-2.0)
                    .size(32.0)
                    .bg(ui::red()),
            ),
        ui::Bounds::new(0.0, 0.0, 32.0, 32.0),
        ui::TextStyle::default(),
        &layer,
        Duration::ZERO,
    );
    scene.frame(1.0);
    near(scene.pixel(0, 16), [0, 0, 255, 255]);
    near(scene.pixel(16, 0), [0, 0, 255, 255]);
    near(scene.pixel(16, 16), [255, 0, 0, 255]);
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn asymmetric_borders_and_individual_corners_match_pixels_and_hits_at_five_scales() {
    let mut scene = Scene::new((96, 80)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    let mut ui = ui::Ui::new();
    for scale in [1.0_f32, 1.25, 1.5, 1.75, 2.0] {
        scene.frame(scale);
        layer.clear();
        ui.draw(
            ui::div()
                .id("box")
                .w(32.0)
                .h(24.0)
                .bg(ui::white())
                .border_t(1.0 / scale)
                .border_r(3.0 / scale)
                .border_b(4.0 / scale)
                .border_l(2.0 / scale)
                .border_color(ui::blue())
                .rounded_tl(6.0)
                .rounded_br(5.0)
                .overflow_hidden()
                .on_action(7)
                .child(ui::div().id("content").size_full().bg(ui::red())),
            ui::Bounds::new(0.0, 0.0, 32.0, 24.0),
            ui::TextStyle::default(),
            &layer,
            Duration::ZERO,
        );
        scene.frame(scale);
        let (w, h) = ((32.0 * scale) as u32, (24.0 * scale) as u32);
        near(scene.pixel(w / 2, 0), [0, 0, 255, 255]);
        near(scene.pixel(0, h / 2), [0, 0, 255, 255]);
        near(scene.pixel(1, h / 2), [0, 0, 255, 255]);
        near(scene.pixel(2, h / 2), [255, 0, 0, 255]);
        near(scene.pixel(w - 3, h / 2), [0, 0, 255, 255]);
        near(scene.pixel(w / 2, h - 4), [0, 0, 255, 255]);
        near(scene.pixel(w / 2, h - 5), [255, 0, 0, 255]);
        near(scene.pixel(0, 0), [0, 0, 0, 255]);
        near(scene.pixel(w - 1, h - 1), [0, 0, 0, 255]);
        near(scene.pixel(w - 1, 0), [0, 0, 255, 255]);
        near(scene.pixel(0, h - 1), [0, 0, 255, 255]);
        let content = ui.bounds("content").unwrap();
        assert!((content.x * scale - 2.0).abs() < 0.001);
        assert!((content.y * scale - 1.0).abs() < 0.001);
        assert!((content.width * scale - (w - 5) as f32).abs() < 0.001);
        assert!((content.height * scale - (h - 5) as f32).abs() < 0.001);
        for (point, visible) in [
            ((0.1, 0.1), false),
            ((31.9, 0.1), true),
            ((0.1, 23.9), true),
            ((31.9, 23.9), false),
        ] {
            ui.responses().for_each(drop);
            ui.pointer_move(Some(point), Duration::ZERO);
            ui.pointer_down(Duration::ZERO);
            ui.pointer_up(Duration::ZERO);
            assert_eq!(
                ui.responses()
                    .any(|r| r.event == ui::Event::Click && r.action == Some(7)),
                visible
            );
        }
    }
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn translucent_oversized_opposing_borders_blend_only_once() {
    let mut scene = Scene::new((80, 48)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    scene.frame(1.0);
    let mut ui = ui::Ui::new();
    for rounded in [false, true] {
        layer.clear();
        // Compare against one plain translucent overlay in this renderer's
        // sRGB target, rather than assuming gamma-encoded channel arithmetic.
        layer.draw_rectangle((40.0, 0.0), (36.0, 36.0), ui::blue(), super::Rounding::NONE);
        layer.draw_rectangle(
            (40.0, 0.0),
            (36.0, 36.0),
            super::Color::rgba(255, 0, 0, 128),
            super::Rounding::NONE,
        );
        ui.draw(
            ui::div()
                .size(36.0)
                .bg(ui::blue())
                .border_20()
                .border_color(super::Color::rgba(255, 0, 0, 128))
                .when(rounded, |d| d.rounded_lg()),
            ui::Bounds::new(0.0, 0.0, 36.0, 36.0),
            ui::TextStyle::default(),
            &layer,
            Duration::ZERO,
        );
        scene.frame(1.0);
        let single_blend = scene.pixel(58, 18);
        near(scene.pixel(18, 18), single_blend);
        near(scene.pixel(30, 18), single_blend);
    }
}

#[test]
#[ignore = "explicit frontend GPU pixel gate; requires an adapter"]
fn unequal_border_edges_leave_the_correct_elliptical_transparent_inner_corner() {
    let mut scene = Scene::new((80, 80)).expect("frontend pixel gate requires a GPU adapter");
    let layer = scene.layer();
    scene.frame(1.0);
    layer.clear();
    layer.draw_rectangle((0.0, 0.0), (80.0, 80.0), ui::green(), super::Rounding::NONE);
    let mut ui = ui::Ui::new();
    ui.draw(
        ui::div()
            .size(64.0)
            .rounded(24.0)
            .border_t_4()
            .border_r_8()
            .border_b_12()
            .border_l_16()
            .border_color(ui::blue()),
        ui::Bounds::new(0.0, 0.0, 64.0, 64.0),
        ui::TextStyle::default(),
        &layer,
        Duration::ZERO,
    );
    scene.frame(1.0);
    // Inner TL radius is 8 horizontally and 20 vertically, centered at (24,24).
    near(scene.pixel(18, 6), [0, 0, 255, 255]);
    near(scene.pixel(21, 9), [0, 128, 0, 255]);
    near(scene.pixel(30, 30), [0, 128, 0, 255]);
    near(scene.pixel(5, 7), [0, 128, 0, 255]);
}
