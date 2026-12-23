//! A composited overlay keeps its Atomos display list alive during exit. This
//! retains real drawing commands, not closures borrowing a view that went away.
//! Input closes immediately; only the visual layer remains until the fade ends.
use super::{
    Bounds, Effect, ElementId, IntoBorrowedElement, Response, TextStyle, Transition, Ui,
    animation::Motion,
};
use crate::renderer::{ClipShape, Layer, LayerInvalidation, Presentation, Renderer};
use std::time::Duration;

#[derive(Debug)]
struct Visibility {
    open: bool,
    motion: Motion,
}

impl Default for Visibility {
    fn default() -> Self {
        let mut motion = Motion::default();
        motion.retarget(
            Effect::default().opacity(0.0),
            Duration::ZERO,
            Transition::default().duration(Duration::ZERO),
        );
        Self {
            open: false,
            motion,
        }
    }
}

impl Visibility {
    fn show(&mut self, now: Duration, timing: Transition) {
        if !self.open {
            self.motion.retarget(Effect::default(), now, timing);
            self.open = true;
        }
    }
    fn hide(&mut self, now: Duration, timing: Transition) {
        if self.open {
            self.motion
                .retarget(Effect::default().opacity(0.0), now, timing);
            self.open = false;
        }
    }
    fn opacity(&self, now: Duration, reduced: bool) -> f32 {
        self.motion.sample(now, reduced).opacity
    }
    fn active(&self, now: Duration, reduced: bool) -> bool {
        self.motion.active(now, reduced)
    }
    fn finished(&self, now: Duration, reduced: bool) -> bool {
        !self.open && !self.active(now, reduced)
    }
}

pub struct Overlay {
    ui: Ui,
    layer: Layer,
    visibility: Visibility,
    painted: bool,
    redraw: bool,
    opacity: Option<f32>,
    presentation: Presentation,
}

impl Overlay {
    pub fn new(renderer: &mut Renderer) -> Self {
        Self::from_layer(renderer.new_layer_top(LayerInvalidation::Manual))
    }

    /// Build an overlay on a layer supplied by the host.
    pub fn from_layer(layer: Layer) -> Self {
        Self {
            ui: Ui::new(),
            layer,
            visibility: Visibility::default(),
            painted: false,
            redraw: false,
            opacity: None,
            presentation: Presentation::default(),
        }
    }
    /// Discard presentation and input immediately, including an in-flight exit.
    pub fn clear(&mut self) {
        self.ui.clear();
        self.layer.clear();
        self.layer.set_presentation(Presentation::default());
        self.layer.set_clip(None).expect("clear clip");
        self.visibility = Visibility::default();
        self.painted = false;
        self.redraw = false;
        self.opacity = None;
        self.presentation = Presentation::default();
    }
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.ui.set_reduced_motion(reduced);
        if reduced {
            self.visibility.motion.finish();
        }
    }
    pub fn animated(&self, now: Duration) -> bool {
        self.redraw || self.visibility.active(now, false) || self.ui.animated(now)
    }
    pub fn is_open(&self) -> bool {
        self.visibility.open
    }
    pub fn ui(&self) -> &Ui {
        &self.ui
    }
    pub fn pointer_move(&mut self, point: Option<(f32, f32)>, now: Duration) {
        if self.is_open() {
            self.ui.pointer_move(point, now);
        }
    }
    pub fn mouse_down(&mut self, event: &super::MouseDownEvent, now: Duration) {
        if self.is_open() {
            self.ui.mouse_down(event, now);
        }
    }
    pub fn mouse_up(&mut self, event: &super::MouseUpEvent, now: Duration) {
        if self.is_open() {
            self.ui.mouse_up(event, now);
        }
    }
    pub fn pointer_down_with_modifiers(&mut self, modifiers: super::Modifiers, now: Duration) {
        if self.is_open() {
            self.ui.pointer_down_with_modifiers(modifiers, now);
        }
    }
    pub fn pointer_up_with_modifiers(&mut self, modifiers: super::Modifiers, now: Duration) {
        if self.is_open() {
            self.ui.pointer_up_with_modifiers(modifiers, now);
        }
    }
    pub fn pointer_down(&mut self, now: Duration) {
        if self.is_open() {
            self.ui.pointer_down(now);
        }
    }
    pub fn pointer_up(&mut self, now: Duration) {
        if self.is_open() {
            self.ui.pointer_up(now);
        }
    }
    pub fn focus(&mut self, id: Option<u64>, now: Duration) {
        if self.is_open() {
            self.ui.focus(id, now);
        }
    }
    pub fn deactivate(&mut self, now: Duration) {
        self.ui.deactivate(now);
    }
    pub fn key_down(
        &mut self,
        event: &super::KeyDownEvent,
        window: &mut super::Window,
        cx: &mut super::App,
    ) -> super::KeyDispatchResult {
        if self.is_open() {
            self.ui.key_down(event, window, cx)
        } else {
            super::KeyDispatchResult::default()
        }
    }
    pub fn key_up(
        &mut self,
        event: &super::KeyUpEvent,
        window: &mut super::Window,
        cx: &mut super::App,
    ) -> super::KeyDispatchResult {
        if self.is_open() {
            self.ui.key_up(event, window, cx)
        } else {
            super::KeyDispatchResult::default()
        }
    }
    pub fn dispatch_events(&mut self, window: &mut super::Window, cx: &mut super::App) -> bool {
        self.ui.dispatch_events(window, cx)
    }
    pub fn responses(&mut self) -> impl Iterator<Item = Response> + '_ {
        self.ui.responses()
    }
    pub fn bounds(&self, id: impl Into<ElementId>) -> Option<Bounds> {
        self.ui.bounds(id)
    }

    pub fn show<'a>(
        &mut self,
        root: impl IntoBorrowedElement<'a>,
        bounds: Bounds,
        text: TextStyle,
        now: Duration,
        enter: Transition,
    ) {
        self.visibility.show(now, self.timing(enter));
        self.layer.clear();
        self.redraw = self.ui.draw(root, bounds, text, &self.layer, now);
        self.painted = true;
        self.composite(now);
    }

    pub fn show_in<'a>(
        &mut self,
        root: impl IntoBorrowedElement<'a>,
        bounds: Bounds,
        text: TextStyle,
        window: &mut super::Window,
        cx: &mut super::App,
        enter: Transition,
    ) {
        let now = window.elapsed;
        self.visibility.show(now, self.timing(enter));
        self.layer.clear();
        self.redraw = self.ui.draw_in(root, bounds, text, &self.layer, window, cx);
        self.painted = true;
        self.composite(now);
    }

    /// Called after the logical overlay closes. The last display list remains
    /// available without retaining references to its old application model.
    pub fn hide(&mut self, now: Duration, exit: Transition) {
        self.redraw = false;
        if self.visibility.open {
            self.ui.deactivate(now);
            self.ui.pending.clear();
            self.ui.unregister_focus();
        }
        self.visibility.hide(now, self.timing(exit));
        if self.visibility.finished(now, false) {
            if self.painted {
                self.layer.clear();
                self.layer.set_presentation(Presentation::default());
                self.layer.set_clip(None).expect("clear overlay clip");
                self.ui.clear();
                self.opacity = None;
                self.painted = false;
            }
        } else {
            self.composite(now);
        }
    }

    fn timing(&self, mut timing: Transition) -> Transition {
        if self.ui.reduced_motion {
            timing.duration = timing.duration.min(Duration::from_millis(100));
        }
        timing
    }
    /// Paint-only transform and clip never alter logical hit/focus bounds.
    pub fn set_presentation(&mut self, value: Presentation) {
        if self.presentation != value {
            self.presentation = value;
            self.opacity = None;
        }
    }
    pub fn set_paint_clip(&self, clip: Option<ClipShape>) {
        self.layer.set_clip(clip).expect("overlay paint clip");
    }
    pub fn opacity(&self, now: Duration) -> f32 {
        self.visibility.opacity(now, false)
    }
    pub fn visible(&self) -> bool {
        self.painted
    }
    fn composite(&mut self, now: Duration) {
        let alpha = self.opacity(now);
        if self.opacity == Some(alpha) {
            return;
        }
        self.opacity = Some(alpha);
        let mut p = self.presentation;
        p.opacity *= alpha;
        self.layer.set_presentation(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::Easing;
    fn timing() -> Transition {
        Transition::default()
            .duration(Duration::from_millis(200))
            .easing(Easing::Linear)
    }

    #[test]
    fn closing_removes_input_immediately_and_finishes_at_the_exit_deadline() {
        let mut state = Visibility::default();
        state.show(Duration::ZERO, timing());
        assert!(state.open);
        assert_eq!(state.opacity(Duration::from_millis(100), false), 0.5);
        state.hide(Duration::from_millis(100), timing());
        assert!(!state.open);
        assert_eq!(state.opacity(Duration::from_millis(200), false), 0.25);
        assert!(!state.finished(Duration::from_millis(299), false));
        assert!(state.finished(Duration::from_millis(300), false));
    }
    #[test]
    fn rapid_reopening_continues_from_the_current_opacity_without_restarting_each_frame() {
        let mut state = Visibility::default();
        state.show(Duration::ZERO, timing());
        state.show(Duration::from_millis(100), timing());
        assert_eq!(state.opacity(Duration::from_millis(100), false), 0.5);
        state.hide(Duration::from_millis(200), timing());
        state.show(Duration::from_millis(300), timing());
        assert_eq!(state.opacity(Duration::from_millis(300), false), 0.5);
        assert_eq!(state.opacity(Duration::from_millis(400), false), 0.75);
    }
    #[test]
    fn zero_duration_and_reduced_motion_never_leave_an_exit_waiting() {
        let mut state = Visibility::default();
        let instant = timing().duration(Duration::ZERO);
        state.show(Duration::ZERO, instant);
        assert_eq!(state.opacity(Duration::ZERO, false), 1.0);
        state.hide(Duration::ZERO, instant);
        assert!(state.finished(Duration::ZERO, false));
        state.show(Duration::ZERO, timing());
        state.hide(Duration::from_millis(100), timing());
        assert!(state.finished(Duration::from_millis(100), true));
    }
}
