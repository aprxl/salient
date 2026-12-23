//! Typed activation payloads. Coordinates use Atomos logical window pixels.
use super::{Bounds, Modifiers};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum KeyboardButton {
    #[default]
    Enter,
    Space,
}
impl KeyboardButton {
    pub(super) fn from_key(key: &str) -> Option<Self> {
        match key {
            "enter" => Some(Self::Enter),
            "space" => Some(Self::Space),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NavigationDirection {
    Back,
    Forward,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MouseButton {
    #[default]
    Left,
    Right,
    Middle,
    Navigate(NavigationDirection),
    Other(u16),
}
impl From<winit::event::MouseButton> for MouseButton {
    fn from(button: winit::event::MouseButton) -> Self {
        use winit::event::MouseButton as Native;
        match button {
            Native::Left => Self::Left,
            Native::Right => Self::Right,
            Native::Middle => Self::Middle,
            Native::Back => Self::Navigate(NavigationDirection::Back),
            Native::Forward => Self::Navigate(NavigationDirection::Forward),
            Native::Other(value) => Self::Other(value),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MouseDownEvent {
    pub button: MouseButton,
    pub position: (f32, f32),
    pub modifiers: Modifiers,
    pub click_count: usize,
    pub first_mouse: bool,
}
impl MouseDownEvent {
    pub fn is_focusing(&self) -> bool {
        self.button == MouseButton::Left
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MouseUpEvent {
    pub button: MouseButton,
    pub position: (f32, f32),
    pub modifiers: Modifiers,
    pub click_count: usize,
}
impl MouseUpEvent {
    pub fn is_focusing(&self) -> bool {
        self.button == MouseButton::Left
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MouseClickEvent {
    pub down: MouseDownEvent,
    pub up: MouseUpEvent,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeyboardClickEvent {
    pub button: KeyboardButton,
    pub bounds: Bounds,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClickEvent {
    Mouse(MouseClickEvent),
    Keyboard(KeyboardClickEvent),
}
impl Default for ClickEvent {
    fn default() -> Self {
        Self::Keyboard(KeyboardClickEvent::default())
    }
}
impl ClickEvent {
    pub fn modifiers(&self) -> Modifiers {
        match self {
            Self::Mouse(event) => event.up.modifiers,
            Self::Keyboard(_) => Modifiers::none(),
        }
    }
    pub fn position(&self) -> (f32, f32) {
        match self {
            Self::Mouse(event) => event.up.position,
            Self::Keyboard(event) => (event.bounds.x, event.bounds.bottom()),
        }
    }
    pub fn mouse_position(&self) -> Option<(f32, f32)> {
        match self {
            Self::Mouse(event) => Some(event.up.position),
            Self::Keyboard(_) => None,
        }
    }
    pub fn is_right_click(&self) -> bool {
        matches!(self, Self::Mouse(event) if event.down.button == MouseButton::Right && event.up.button == MouseButton::Right)
    }
    pub fn is_middle_click(&self) -> bool {
        matches!(self, Self::Mouse(event) if event.down.button == MouseButton::Middle && event.up.button == MouseButton::Middle)
    }
    pub fn is_secondary(&self) -> bool {
        self.is_right_click()
    }
    pub fn standard_click(&self) -> bool {
        match self {
            Self::Keyboard(_) => true,
            Self::Mouse(event) => {
                event.down.button == MouseButton::Left && event.up.button == MouseButton::Left
            }
        }
    }
    pub fn first_focus(&self) -> bool {
        matches!(self, Self::Mouse(event) if event.down.first_mouse)
    }
    pub fn click_count(&self) -> usize {
        match self {
            Self::Mouse(event) => event.up.click_count,
            Self::Keyboard(_) => 1,
        }
    }
    pub fn is_keyboard(&self) -> bool {
        matches!(self, Self::Keyboard(_))
    }
}

#[derive(Clone, Copy)]
pub(super) struct KeyboardPress {
    pub node: crate::layout::NodeId,
    pub generation: u64,
    pub button: KeyboardButton,
}
