//! Typed keyboard payloads and GPUI-shaped capture/bubble listener declarations.
use super::{App, Div, FocusHandle, Ui, Window};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Modifiers {
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub platform: bool,
    pub function: bool,
}
impl Modifiers {
    pub fn modified(&self) -> bool {
        self.control || self.alt || self.shift || self.platform || self.function
    }
    pub fn secondary(&self) -> bool {
        if cfg!(target_os = "macos") {
            self.platform
        } else {
            self.control
        }
    }
    pub fn none() -> Self {
        Self::default()
    }
}
impl From<winit::keyboard::ModifiersState> for Modifiers {
    fn from(value: winit::keyboard::ModifiersState) -> Self {
        Self {
            control: value.control_key(),
            alt: value.alt_key(),
            shift: value.shift_key(),
            platform: value.super_key(),
            function: false,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Keystroke {
    pub modifiers: Modifiers,
    pub key: String,
    pub key_char: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyDownEvent {
    pub keystroke: Keystroke,
    pub is_held: bool,
    pub prefer_character_input: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyUpEvent {
    pub keystroke: Keystroke,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DispatchPhase {
    Capture,
    Bubble,
}
type DownCallback = dyn Fn(&KeyDownEvent, &mut Window, &mut App);
type UpCallback = dyn Fn(&KeyUpEvent, &mut Window, &mut App);
#[derive(Clone)]
pub(super) struct Keyboard {
    pub focus: Option<FocusHandle>,
    pub focusable: bool,
    pub tab_index: Option<isize>,
    pub tab_stop: Option<bool>,
    pub down: Vec<(DispatchPhase, Rc<DownCallback>)>,
    pub up: Vec<(DispatchPhase, Rc<UpCallback>)>,
}
impl Default for Keyboard {
    fn default() -> Self {
        Self {
            focus: None,
            focusable: false,
            tab_index: None,
            tab_stop: None,
            down: Vec::new(),
            up: Vec::new(),
        }
    }
}
impl Div<'_> {
    fn keyboard_mut(&mut self) -> &mut Keyboard {
        Rc::make_mut(
            self.keyboard
                .get_or_insert_with(|| Rc::new(Keyboard::default())),
        )
    }
    pub fn track_focus(mut self, handle: &FocusHandle) -> Self {
        let keyboard = self.keyboard_mut();
        keyboard.focus = Some(handle.clone());
        keyboard.focusable = true;
        self
    }
    pub fn focusable(mut self) -> Self {
        self.keyboard_mut().focusable = true;
        self
    }
    pub fn tab_index(mut self, index: isize) -> Self {
        let keyboard = self.keyboard_mut();
        keyboard.tab_index = Some(index);
        keyboard.tab_stop = Some(true);
        keyboard.focusable = true;
        self
    }
    pub fn tab_stop(mut self, stop: bool) -> Self {
        self.keyboard_mut().tab_stop = Some(stop);
        self
    }
    pub fn on_key_down(
        mut self,
        listener: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.keyboard_mut()
            .down
            .push((DispatchPhase::Bubble, Rc::new(listener)));
        self
    }
    pub fn capture_key_down(
        mut self,
        listener: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.keyboard_mut()
            .down
            .push((DispatchPhase::Capture, Rc::new(listener)));
        self
    }
    pub fn on_key_up(
        mut self,
        listener: impl Fn(&KeyUpEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.keyboard_mut()
            .up
            .push((DispatchPhase::Bubble, Rc::new(listener)));
        self
    }
    pub fn capture_key_up(
        mut self,
        listener: impl Fn(&KeyUpEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.keyboard_mut()
            .up
            .push((DispatchPhase::Capture, Rc::new(listener)));
        self
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyDispatchResult {
    pub handled: bool,
    pub redraw: bool,
}

impl Ui {
    pub(super) fn bind_window(&mut self, window: &Window) {
        let same = self
            .focus_window
            .upgrade()
            .is_some_and(|state| Rc::ptr_eq(&state, &window.focus));
        if !same {
            self.unregister_focus();
            self.focus_window = Rc::downgrade(&window.focus);
            if !window.focus.borrow().managed
                && let Some(handle) = self
                    .focused
                    .and_then(|node| self.hits.iter().find(|hit| hit.node == node))
                    .and_then(|hit| hit.focus.clone())
            {
                window.focus.borrow_mut().set(Some(handle));
            }
        }
    }
    pub(super) fn unregister_focus(&mut self) {
        self.keyboard_press = None;
        if let Some(state) = self.focus_window.upgrade() {
            state.borrow_mut().remove_owner(self.ui_id);
        }
    }
    pub(super) fn register_focus(&mut self) {
        if let Some(state) = self.focus_window.upgrade() {
            state.borrow_mut().update_owner(self.ui_id, &self.hits);
        }
    }
    pub(super) fn sync_focus(&mut self, now: std::time::Duration) -> bool {
        let Some(state) = self.focus_window.upgrade() else {
            return false;
        };
        let active = {
            let state = state.borrow();
            if !state.managed {
                return false;
            }
            state.active_id()
        };
        let node = active.and_then(|id| {
            self.hits
                .iter()
                .find(|hit| hit.visible && hit.focus.as_ref().map(FocusHandle::id) == Some(id))
                .map(|hit| hit.node)
        });
        let changed = node != self.focused;
        self.focus_node(node, now);
        changed
    }
    fn key_path(&self) -> Vec<Rc<Keyboard>> {
        let mut path = Vec::new();
        let mut at = self.focused.and_then(|node| {
            self.hits
                .iter()
                .position(|hit| hit.node == node && hit.visible)
        });
        while let Some(index) = at {
            let hit = &self.hits[index];
            if let Some(keyboard) = &hit.keyboard {
                path.push(keyboard.clone());
            }
            at = hit.parent;
        }
        path
    }
    pub fn key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut App,
    ) -> KeyDispatchResult {
        self.bind_window(window);
        window.note_keyboard_input(cx);
        let mut changed = self.sync_focus(window.elapsed);
        let notified = self.dispatch_events(window, cx);
        changed |= self.sync_focus(window.elapsed);
        let path = self.key_path();
        let generation = window.focus.borrow().generation;
        cx.begin_event();
        window.begin_event();
        for phase in [DispatchPhase::Capture, DispatchPhase::Bubble] {
            for offset in 0..path.len() {
                let index = if phase == DispatchPhase::Capture {
                    path.len() - 1 - offset
                } else {
                    offset
                };
                for (listener_phase, listener) in &path[index].down {
                    if *listener_phase != phase {
                        continue;
                    }
                    if cx.propagation_stopped() || window.focus.borrow().generation != generation {
                        break;
                    }
                    listener(event, window, cx);
                }
                if cx.propagation_stopped() || window.focus.borrow().generation != generation {
                    break;
                }
            }
        }
        let blocked = cx.propagation_stopped()
            || window.default_prevented()
            || window.focus.borrow().generation != generation;
        self.keyboard_press = None;
        if !blocked
            && !event.keystroke.modifiers.modified()
            && let Some(button) = super::KeyboardButton::from_key(&event.keystroke.key)
            && let Some(hit) = self
                .focused
                .and_then(|node| self.hits.iter().find(|hit| hit.node == node && hit.visible))
            && (hit.click.is_some()
                || hit
                    .listeners
                    .iter()
                    .any(|listener| listener.keyboard_activation))
        {
            self.keyboard_press = Some(super::click::KeyboardPress {
                node: hit.node,
                generation,
                button,
            });
        }
        KeyDispatchResult {
            handled: blocked || self.keyboard_press.is_some(),
            redraw: cx.take_redraw() || changed || notified,
        }
    }
    pub fn key_up(
        &mut self,
        event: &KeyUpEvent,
        window: &mut Window,
        cx: &mut App,
    ) -> KeyDispatchResult {
        self.bind_window(window);
        window.note_keyboard_input(cx);
        let mut changed = self.sync_focus(window.elapsed);
        let notified = self.dispatch_events(window, cx);
        changed |= self.sync_focus(window.elapsed);
        let path = self.key_path();
        let generation = window.focus.borrow().generation;
        cx.begin_event();
        window.begin_event();
        for phase in [DispatchPhase::Capture, DispatchPhase::Bubble] {
            for offset in 0..path.len() {
                let index = if phase == DispatchPhase::Capture {
                    path.len() - 1 - offset
                } else {
                    offset
                };
                for (listener_phase, listener) in &path[index].up {
                    if *listener_phase != phase {
                        continue;
                    }
                    if cx.propagation_stopped() || window.focus.borrow().generation != generation {
                        break;
                    }
                    listener(event, window, cx);
                }
                if cx.propagation_stopped() || window.focus.borrow().generation != generation {
                    break;
                }
            }
        }
        let blocked = cx.propagation_stopped()
            || window.default_prevented()
            || window.focus.borrow().generation != generation;
        let press = self.keyboard_press.take();
        let target = press
            .filter(|press| {
                !blocked
                    && press.generation == generation
                    && self.focused == Some(press.node)
                    && !event.keystroke.modifiers.modified()
                    && super::KeyboardButton::from_key(&event.keystroke.key) == Some(press.button)
            })
            .and_then(|press| {
                self.hits
                    .iter()
                    .find(|hit| hit.node == press.node && hit.visible)
                    .map(|hit| {
                        (
                            press.node,
                            super::KeyboardClickEvent {
                                button: press.button,
                                bounds: hit.bounds,
                            },
                        )
                    })
            });
        let activated = target.is_some();
        let clicked = if let Some((node, event)) = target {
            self.emit_click(node, super::ClickEvent::Keyboard(event), window.elapsed);
            self.dispatch_events(window, cx)
        } else {
            false
        };
        KeyDispatchResult {
            handled: blocked || activated,
            redraw: cx.take_redraw() || changed || notified || clicked || activated,
        }
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        self.unregister_focus();
    }
}
