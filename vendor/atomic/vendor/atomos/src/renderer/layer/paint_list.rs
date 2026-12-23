//! Reusable logical drawing commands. Replay changes paint, never UI layout.
use super::*;

#[derive(Clone)]
pub struct PaintList {
    commands: Rc<[DrawCommand]>,
    owner: Rc<RefCell<TextStack>>,
}
impl PaintList {
    pub fn len(&self) -> usize {
        self.commands.len()
    }
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }
    pub fn text_runs(&self) -> usize {
        self.commands
            .iter()
            .filter(|c| matches!(c, DrawCommand::Text { .. } | DrawCommand::StyledText { .. }))
            .count()
    }
}
impl Layer {
    /// Record a balanced paint scope without adding it to the current frame.
    /// The returned list owns its commands, not the caller's view or closures.
    pub fn capture<R>(&self, paint: impl FnOnce(&Layer) -> R) -> (R, PaintList) {
        let start = self.0.borrow().pending.len();
        let result = paint(self);
        let mut inner = self.0.borrow_mut();
        let commands = inner.pending.drain(start..).collect::<Vec<_>>().into();
        (
            result,
            PaintList {
                commands,
                owner: inner.text_stack.clone(),
            },
        )
    }

    /// Record a balanced scope in the current frame and retain its commands
    /// for later replay. The caller's surrounding clip stays in the frame.
    pub fn retain_paint(&self, paint: impl FnOnce(&Layer)) -> PaintList {
        let start = self.0.borrow().pending.len();
        paint(self);
        let inner = self.0.borrow();
        PaintList {
            commands: inner.pending[start..].into(),
            owner: inner.text_stack.clone(),
        }
    }

    /// Append a recorded scope, translated and faded in logical paint space.
    /// Surround replay with `with_clip` for a reveal independent of hit bounds.
    pub fn replay(&self, list: &PaintList, offset: (f32, f32), opacity: f32) -> Result<(), String> {
        let mut inner = self.0.borrow_mut();
        if !Rc::ptr_eq(&inner.text_stack, &list.owner) {
            return Err("paint list belongs to another renderer".into());
        }
        if !offset.0.is_finite() || !offset.1.is_finite() || !opacity.is_finite() {
            return Err("non-finite paint presentation".into());
        }
        if opacity <= 0. {
            return Ok(());
        }
        for command in list.commands.iter() {
            inner.push(command.presented(offset, opacity.min(1.)));
        }
        Ok(())
    }
}
