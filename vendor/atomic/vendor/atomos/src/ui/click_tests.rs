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
            ..Default::default()
        },
        is_held: false,
        prefer_character_input: false,
    }
}
fn up(key: &str) -> KeyUpEvent {
    KeyUpEvent {
        keystroke: down(key).keystroke,
    }
}

#[test]
fn keyboard_clicks_activate_once_on_matching_release_with_current_bounds_and_no_mouse_position() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let events = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::new(RefCell::new(Vec::new()));
    let parent_clicks = Rc::new(Cell::new(0));
    let make = |left| {
        let events = events.clone();
        let log_up = log.clone();
        let log_click = log.clone();
        let parent = parent_clicks.clone();
        div()
            .size_full()
            .on_click(move |_, _, _| parent.set(parent.get() + 1))
            .child(
                div()
                    .id("button")
                    .track_focus(&focus)
                    .size(32.0)
                    .ml(left)
                    .on_key_up(move |_, _, _| log_up.borrow_mut().push("up"))
                    .on_click(move |event, _, cx| {
                        events.borrow_mut().push(*event);
                        log_click.borrow_mut().push("click");
                        cx.notify();
                    }),
            )
    };
    let mut window = window();
    window.focus(&focus, &mut cx);
    let mut ui = Ui::new();
    ui.layout_with_context(make(0.0), &mut window, &text(), &Measure(1.0), &mut cx);
    assert!(ui.key_down(&down("enter"), &mut window, &mut cx).handled);
    let mut repeat = down("enter");
    repeat.is_held = true;
    ui.key_down(&repeat, &mut window, &mut cx);
    assert!(events.borrow().is_empty());
    ui.layout_with_context(make(20.0), &mut window, &text(), &Measure(1.0), &mut cx);
    assert!(ui.key_up(&up("enter"), &mut window, &mut cx).handled);
    let event = events.borrow()[0];
    assert_eq!(
        event,
        ClickEvent::Keyboard(KeyboardClickEvent {
            button: KeyboardButton::Enter,
            bounds: Bounds::new(20.0, 0.0, 32.0, 32.0)
        })
    );
    assert_eq!(event.position(), (20.0, 32.0));
    assert_eq!(event.mouse_position(), None);
    assert!(event.standard_click() && event.is_keyboard());
    assert_eq!(event.click_count(), 1);
    assert_eq!(&*log.borrow(), &["up", "click"]);
    assert_eq!(
        parent_clicks.get(),
        0,
        "only the focused control activates by keyboard"
    );
    ui.key_up(&up("enter"), &mut window, &mut cx);
    assert_eq!(
        events.borrow().len(),
        1,
        "an unmatched release cannot click again"
    );
    ui.key_down(&down("space"), &mut window, &mut cx);
    ui.key_up(&up("space"), &mut window, &mut cx);
    assert_eq!(events.borrow().len(), 2);
}

#[test]
fn keyboard_activation_cancels_for_intervening_keys_modifiers_focus_aba_and_deactivation() {
    let mut cx = App::default();
    let a = cx.focus_handle();
    let b = cx.focus_handle();
    let count = Rc::new(Cell::new(0));
    let sink = count.clone();
    let root = div()
        .size_full()
        .child(
            div()
                .track_focus(&a)
                .size(32.0)
                .on_click(move |_, _, _| sink.set(sink.get() + 1)),
        )
        .child(div().track_focus(&b).size(32.0));
    let mut window = window();
    window.focus(&a, &mut cx);
    let mut ui = Ui::new();
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    ui.key_down(&down("enter"), &mut window, &mut cx);
    ui.key_up(&up("space"), &mut window, &mut cx);
    ui.key_down(&down("space"), &mut window, &mut cx);
    ui.key_down(&down("x"), &mut window, &mut cx);
    ui.key_up(&up("space"), &mut window, &mut cx);
    ui.key_down(&down("space"), &mut window, &mut cx);
    ui.key_up(&up("x"), &mut window, &mut cx);
    ui.key_up(&up("space"), &mut window, &mut cx);
    let mut modified = down("enter");
    modified.keystroke.modifiers.shift = true;
    ui.key_down(&modified, &mut window, &mut cx);
    ui.key_up(&up("enter"), &mut window, &mut cx);
    ui.key_down(&down("enter"), &mut window, &mut cx);
    ui.key_up(
        &KeyUpEvent {
            keystroke: modified.keystroke,
        },
        &mut window,
        &mut cx,
    );
    ui.key_down(&down("space"), &mut window, &mut cx);
    window.focus(&b, &mut cx);
    window.focus(&a, &mut cx);
    ui.key_up(&up("space"), &mut window, &mut cx);
    ui.key_down(&down("enter"), &mut window, &mut cx);
    ui.deactivate(Duration::ZERO);
    ui.key_up(&up("enter"), &mut window, &mut cx);
    assert_eq!(count.get(), 0);
    ui.key_down(&down("space"), &mut window, &mut cx);
    ui.key_up(&up("space"), &mut window, &mut cx);
    assert_eq!(count.get(), 1, "cancellation does not poison later input");
}

#[test]
fn preventing_keyboard_defaults_keeps_key_bubbling_and_resets_for_the_next_event() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let mode = Rc::new(Cell::new(1));
    let clicks = Rc::new(Cell::new(0));
    let bubbles = Rc::new(Cell::new(0));
    let capture_mode = mode.clone();
    let up_mode = mode.clone();
    let sink = clicks.clone();
    let bubbled = bubbles.clone();
    let root = div()
        .size_full()
        .capture_key_down(move |_, window, _| {
            if capture_mode.get() == 1 {
                window.prevent_default();
            }
        })
        .on_key_down(move |_, _, _| bubbled.set(bubbled.get() + 1))
        .child(
            div()
                .track_focus(&focus)
                .size(32.0)
                .on_key_up(move |_, window, _| {
                    if up_mode.get() == 2 {
                        window.prevent_default();
                    }
                })
                .on_click(move |_, _, _| sink.set(sink.get() + 1)),
        );
    let mut window = window();
    window.focus(&focus, &mut cx);
    let mut ui = Ui::new();
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    assert!(ui.key_down(&down("enter"), &mut window, &mut cx).handled);
    ui.key_up(&up("enter"), &mut window, &mut cx);
    assert_eq!(bubbles.get(), 1);
    assert_eq!(clicks.get(), 0);
    mode.set(2);
    ui.key_down(&down("space"), &mut window, &mut cx);
    assert!(ui.key_up(&up("space"), &mut window, &mut cx).handled);
    assert_eq!(clicks.get(), 0);
    mode.set(0);
    ui.key_down(&down("enter"), &mut window, &mut cx);
    ui.key_up(&up("enter"), &mut window, &mut cx);
    assert_eq!(clicks.get(), 1);
    assert_eq!(bubbles.get(), 3);
}

#[test]
fn typed_mouse_clicks_preserve_both_events_and_route_auxiliary_buttons_separately() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let events = Rc::new(RefCell::new(Vec::new()));
    let aux = Rc::new(RefCell::new(Vec::new()));
    let primary = events.clone();
    let secondary = aux.clone();
    let root = div()
        .id("button")
        .track_focus(&focus)
        .size(40.0)
        .on_action(17)
        .on_click(move |event, _, _| primary.borrow_mut().push(*event))
        .on_aux_click(move |event, _, _| secondary.borrow_mut().push(*event));
    let mut window = window();
    let mut ui = Ui::new();
    ui.layout_with_context(root, &mut window, &text(), &Measure(1.0), &mut cx);
    let down = MouseDownEvent {
        position: (4.0, 5.0),
        modifiers: Modifiers {
            control: true,
            ..Default::default()
        },
        click_count: 2,
        first_mouse: true,
        ..Default::default()
    };
    let up = MouseUpEvent {
        position: (9.0, 10.0),
        modifiers: Modifiers {
            shift: true,
            ..Default::default()
        },
        click_count: 2,
        ..Default::default()
    };
    ui.mouse_down(&down, Duration::ZERO);
    ui.mouse_up(&up, Duration::from_millis(20));
    ui.dispatch_events(&mut window, &mut cx);
    let event = events.borrow()[0];
    assert_eq!(event, ClickEvent::Mouse(MouseClickEvent { down, up }));
    assert_eq!(event.position(), up.position);
    assert_eq!(event.mouse_position(), Some(up.position));
    assert_eq!(event.modifiers(), up.modifiers);
    assert_eq!(event.click_count(), 2);
    assert!(event.first_focus());
    assert!(focus.is_focused(&window));
    let responses: Vec<_> = ui.responses().filter(|r| r.event == Event::Click).collect();
    assert_eq!(responses[0].action, Some(17));
    window.blur(&mut cx);
    let right = MouseDownEvent {
        button: MouseButton::Right,
        ..down
    };
    let right_up = MouseUpEvent {
        button: MouseButton::Right,
        ..up
    };
    ui.mouse_down(&right, Duration::ZERO);
    ui.mouse_up(&right_up, Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert!(
        !focus.is_focused(&window),
        "auxiliary presses do not focus controls"
    );
    assert_eq!(events.borrow().len(), 1);
    assert_eq!(aux.borrow().len(), 1);
    assert!(aux.borrow()[0].is_secondary());
    assert!(
        ui.responses()
            .filter(|r| r.event == Event::Click)
            .all(|r| r.action.is_none())
    );
    ui.mouse_down(&down, Duration::ZERO);
    ui.mouse_up(&right_up, Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(
        events.borrow().len(),
        1,
        "a different button's release cannot activate the press"
    );
    ui.mouse_up(&up, Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    assert_eq!(events.borrow().len(), 2);
    ui.pointer_down_with_modifiers(down.modifiers, Duration::ZERO);
    ui.pointer_up_with_modifiers(up.modifiers, Duration::ZERO);
    ui.dispatch_events(&mut window, &mut cx);
    let ClickEvent::Mouse(convenience) = events.borrow()[2] else {
        panic!("expected mouse click");
    };
    assert_eq!(convenience.down.modifiers, down.modifiers);
    assert_eq!(convenience.up.modifiers, up.modifiers);
    assert_eq!(convenience.up.click_count, 1);
    assert!(!convenience.down.first_mouse);
}

#[test]
fn removing_or_hiding_a_control_cancels_an_armed_keyboard_click() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let clicks = Rc::new(Cell::new(0));
    let make = |hidden| {
        let count = clicks.clone();
        div().size_full().child(
            div()
                .id("button")
                .track_focus(&focus)
                .size(32.0)
                .when(hidden, |d| d.invisible())
                .on_click(move |_, _, _| count.set(count.get() + 1)),
        )
    };
    let mut window = window();
    let mut ui = Ui::new();
    window.focus(&focus, &mut cx);
    ui.layout_with_context(make(false), &mut window, &text(), &Measure(1.0), &mut cx);
    ui.key_down(&down("space"), &mut window, &mut cx);
    ui.layout_with_context(make(true), &mut window, &text(), &Measure(1.0), &mut cx);
    ui.layout_with_context(make(false), &mut window, &text(), &Measure(1.0), &mut cx);
    window.focus(&focus, &mut cx);
    ui.key_up(&up("space"), &mut window, &mut cx);
    assert_eq!(clicks.get(), 0);
    ui.key_down(&down("enter"), &mut window, &mut cx);
    ui.clear();
    ui.layout_with_context(make(false), &mut window, &text(), &Measure(1.0), &mut cx);
    window.focus(&focus, &mut cx);
    ui.key_up(&up("enter"), &mut window, &mut cx);
    assert_eq!(clicks.get(), 0);
}

#[test]
fn auxiliary_only_listeners_do_not_claim_keyboard_activation() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let mut window = window();
    window.focus(&focus, &mut cx);
    let mut ui = Ui::new();
    ui.layout_with_context(
        div()
            .track_focus(&focus)
            .size(32.0)
            .on_aux_click(|_, _, _| panic!("no keyboard aux click")),
        &mut window,
        &text(),
        &Measure(1.0),
        &mut cx,
    );
    assert!(!ui.key_down(&down("enter"), &mut window, &mut cx).handled);
    assert!(!ui.key_up(&up("enter"), &mut window, &mut cx).handled);
}

#[test]
fn keyboard_numeric_actions_and_click_effects_request_a_redraw_without_a_listener() {
    let mut cx = App::default();
    let focus = cx.focus_handle();
    let mut window = window();
    window.focus(&focus, &mut cx);
    let make = || {
        div()
            .id("button")
            .track_focus(&focus)
            .size(32.0)
            .on_action(7)
            .on_event(
                Event::Click,
                Effect::default().offset(3.0, 0.0),
                Transition::default().duration(Duration::ZERO),
            )
    };
    let mut ui = Ui::new();
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    let solves = ui.layout_stats().solves;
    ui.key_down(&down("enter"), &mut window, &mut cx);
    let result = ui.key_up(&up("enter"), &mut window, &mut cx);
    assert!(
        result.handled && result.redraw,
        "activation must schedule its click effect and numeric response"
    );
    let response = ui
        .responses()
        .find(|response| response.event == Event::Click)
        .unwrap();
    assert_eq!(response.action, Some(7));
    assert!(response.click.as_deref().unwrap().is_keyboard());
    assert_eq!(response.position, None);
    ui.layout_with_context(make(), &mut window, &text(), &Measure(1.0), &mut cx);
    assert_eq!(ui.bounds("button").unwrap().x, 3.0);
    assert_eq!(ui.layout_stats().solves, solves);
}
