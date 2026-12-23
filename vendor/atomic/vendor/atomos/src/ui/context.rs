//! View state and listeners for the element frontend. The native application
//! lifecycle remains Atomos's; this context owns only frontend notification and
//! event propagation. It does not introduce another window or rendering loop.
use super::Window;
use std::{
    cell::{Ref, RefCell},
    ops::{Deref, DerefMut},
    rc::{Rc, Weak},
};

#[derive(Default)]
pub struct App {
    redraw: bool,
    stopped: bool,
}
impl App {
    /// Construct view state with its own typed context. Listeners created during
    /// construction hold a weak handle, so they cannot keep the view alive.
    pub fn new<T: 'static>(&mut self, build: impl FnOnce(&mut Context<T>) -> T) -> Entity<T> {
        let id = EntityId::next();
        let state = Rc::new_cyclic(|entity| {
            let mut cx = Context {
                app: self,
                entity: WeakEntity {
                    state: entity.clone(),
                    id,
                },
            };
            RefCell::new(build(&mut cx))
        });
        Entity { state, id }
    }
    pub fn focus_handle(&mut self) -> super::FocusHandle {
        super::FocusHandle::new()
    }
    pub fn notify(&mut self) {
        self.redraw = true;
    }
    pub fn take_redraw(&mut self) -> bool {
        std::mem::take(&mut self.redraw)
    }
    /// Stop the current bubbling event. Later input events still propagate.
    pub fn stop_propagation(&mut self) {
        self.stopped = true;
    }
    pub(super) fn begin_event(&mut self) {
        self.stopped = false;
    }
    pub(super) fn propagation_stopped(&self) -> bool {
        self.stopped
    }
}

/// A shared handle to frontend view state. Layout/interaction identity is still
/// the retained layout node; cloning an Entity does not clone its model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EntityId(u64);
impl EntityId {
    pub(super) fn next() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self(
            NEXT.fetch_update(
                std::sync::atomic::Ordering::Relaxed,
                std::sync::atomic::Ordering::Relaxed,
                |next| next.checked_add(1),
            )
            .expect("entity identity space exhausted"),
        )
    }
    pub fn value(self) -> u64 {
        self.0
    }
}
pub struct Entity<T> {
    pub(super) state: Rc<RefCell<T>>,
    pub(super) id: EntityId,
}
impl<T> Clone for Entity<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            id: self.id,
        }
    }
}
impl<T> Entity<T> {
    pub fn entity_id(&self) -> EntityId {
        self.id
    }
    pub fn read(&self, _cx: &App) -> Ref<'_, T> {
        self.state.borrow()
    }
    pub fn downgrade(&self) -> WeakEntity<T> {
        WeakEntity {
            state: Rc::downgrade(&self.state),
            id: self.id,
        }
    }
    pub fn update<R>(&self, cx: &mut App, update: impl FnOnce(&mut T, &mut Context<T>) -> R) -> R {
        let mut context = Context {
            app: cx,
            entity: self.downgrade(),
        };
        update(&mut self.state.borrow_mut(), &mut context)
    }
}

pub struct WeakEntity<T> {
    state: Weak<RefCell<T>>,
    id: EntityId,
}
impl<T> Clone for WeakEntity<T> {
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            id: self.id,
        }
    }
}
impl<T> WeakEntity<T> {
    pub fn upgrade(&self) -> Option<Entity<T>> {
        self.state
            .upgrade()
            .map(|state| Entity { state, id: self.id })
    }
    pub fn update<R>(
        &self,
        cx: &mut App,
        update: impl FnOnce(&mut T, &mut Context<T>) -> R,
    ) -> Option<R> {
        self.upgrade().map(|entity| entity.update(cx, update))
    }
}

pub struct Context<'a, T> {
    app: &'a mut App,
    entity: WeakEntity<T>,
}
impl<T> Deref for Context<'_, T> {
    type Target = App;
    fn deref(&self) -> &App {
        self.app
    }
}
impl<T> DerefMut for Context<'_, T> {
    fn deref_mut(&mut self) -> &mut App {
        self.app
    }
}
impl<T: 'static> Context<'_, T> {
    pub fn entity(&self) -> Entity<T> {
        self.entity
            .upgrade()
            .expect("entity is not available during its constructor")
    }
    pub fn weak_entity(&self) -> WeakEntity<T> {
        self.entity.clone()
    }
    /// Bind an event listener to this view, updating its existing state at
    /// dispatch time. Dropping the view makes the callback a no-op.
    pub fn listener<E: ?Sized + 'static>(
        &self,
        listener: impl Fn(&mut T, &E, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        let entity = self.weak_entity();
        move |event, window, cx| {
            entity.update(cx, |view, cx| listener(view, event, window, cx));
        }
    }
}
