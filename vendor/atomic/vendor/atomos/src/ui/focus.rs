//! Logical window focus is shared by the retained UI trees of one native window.
use super::{App, Bounds, EntityId, Hit};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FocusId(u64);
struct Token {
    id: FocusId,
    tab_index: Cell<isize>,
    tab_stop: Cell<bool>,
}
pub struct FocusHandle {
    token: Rc<Token>,
    pub tab_index: isize,
    pub tab_stop: bool,
}
impl FocusHandle {
    pub(super) fn new() -> Self {
        Self {
            token: Rc::new(Token {
                id: FocusId(EntityId::next().value()),
                tab_index: Cell::new(0),
                tab_stop: Cell::new(false),
            }),
            tab_index: 0,
            tab_stop: false,
        }
    }
    pub fn id(&self) -> FocusId {
        self.token.id
    }
    pub fn tab_index(mut self, index: isize) -> Self {
        self.tab_index = index;
        self.token.tab_index.set(index);
        self
    }
    pub fn tab_stop(mut self, stop: bool) -> Self {
        self.tab_stop = stop;
        self.token.tab_stop.set(stop);
        self
    }
    pub fn downgrade(&self) -> WeakFocusHandle {
        WeakFocusHandle {
            token: Rc::downgrade(&self.token),
            id: self.id(),
        }
    }
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(self, cx);
    }
    pub fn is_focused(&self, window: &Window) -> bool {
        window.focus.borrow().active_id() == Some(self.id())
    }
    pub fn contains_focused(&self, window: &Window, _cx: &App) -> bool {
        let state = window.focus.borrow();
        state
            .active_id()
            .is_some_and(|id| state.contains(self.id(), id))
    }
    pub fn within_focused(&self, window: &Window, _cx: &mut App) -> bool {
        let state = window.focus.borrow();
        state
            .active_id()
            .is_some_and(|id| state.contains(id, self.id()))
    }
    pub fn contains(&self, other: &Self, window: &Window) -> bool {
        window.focus.borrow().contains(self.id(), other.id())
    }
}
impl Clone for FocusHandle {
    fn clone(&self) -> Self {
        Self {
            token: self.token.clone(),
            tab_index: self.token.tab_index.get(),
            tab_stop: self.token.tab_stop.get(),
        }
    }
}
impl std::fmt::Debug for FocusHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("FocusHandle").field(&self.id()).finish()
    }
}
impl PartialEq for FocusHandle {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}
impl Eq for FocusHandle {}
#[derive(Clone)]
pub struct WeakFocusHandle {
    token: Weak<Token>,
    id: FocusId,
}
impl WeakFocusHandle {
    pub fn upgrade(&self) -> Option<FocusHandle> {
        self.token.upgrade().map(|token| FocusHandle {
            tab_index: token.tab_index.get(),
            tab_stop: token.tab_stop.get(),
            token,
        })
    }
}

pub struct Window {
    pub bounds: Bounds,
    pub scale_factor: f32,
    pub elapsed: Duration,
    pub(super) focus: Rc<RefCell<FocusState>>,
}
impl Window {
    pub fn new(bounds: Bounds, scale_factor: f32, elapsed: Duration) -> Self {
        Self {
            bounds,
            scale_factor,
            elapsed,
            focus: Rc::new(RefCell::new(FocusState::default())),
        }
    }
    /// A drawing/input context for the same native window, sharing logical focus.
    pub fn fork(&self, bounds: Bounds, scale_factor: f32, elapsed: Duration) -> Self {
        Self {
            bounds,
            scale_factor,
            elapsed,
            focus: self.focus.clone(),
        }
    }
    pub fn focus(&mut self, handle: &FocusHandle, cx: &mut App) {
        if self.focus.borrow_mut().set(Some(handle.clone())) {
            cx.notify();
        }
    }
    pub fn blur(&mut self, cx: &mut App) {
        if self.focus.borrow_mut().set(None) {
            cx.notify();
        }
    }
    /// Prevent default keyboard activation while allowing other listeners.
    pub fn prevent_default(&mut self) {
        self.focus.borrow_mut().default_prevented = true;
    }
    pub fn default_prevented(&self) -> bool {
        self.focus.borrow().default_prevented
    }
    pub(super) fn begin_event(&mut self) {
        self.focus.borrow_mut().default_prevented = false;
    }
    /// The most recent input modality, shared by all UI regions of this window.
    pub fn last_input_was_keyboard(&self) -> bool {
        self.focus.borrow().keyboard_input
    }
    pub(super) fn note_keyboard_input(&mut self, cx: &mut App) {
        if !std::mem::replace(&mut self.focus.borrow_mut().keyboard_input, true) {
            cx.notify();
        }
    }
    pub fn focused(&self, _cx: &App) -> Option<FocusHandle> {
        self.focus
            .borrow()
            .active
            .as_ref()
            .and_then(WeakFocusHandle::upgrade)
    }
    pub fn focus_next(&mut self, cx: &mut App) {
        self.move_focus(1, cx);
    }
    pub fn focus_prev(&mut self, cx: &mut App) {
        self.move_focus(-1, cx);
    }
    fn move_focus(&mut self, delta: isize, cx: &mut App) {
        self.note_keyboard_input(cx);
        let next = {
            let state = self.focus.borrow();
            let mut entries: Vec<_> = state
                .owners
                .values()
                .flat_map(|entries| entries.iter())
                .filter(|entry| entry.handle.upgrade().is_some())
                .collect();
            entries.sort_by_key(|entry| (entry.tab_index, entry.owner, entry.order));
            if entries.is_empty() {
                None
            } else {
                let at = state
                    .active_id()
                    .and_then(|id| entries.iter().position(|entry| entry.id == id));
                (1..=entries.len()).find_map(|step| {
                    let index = at.map_or(
                        if delta > 0 {
                            step - 1
                        } else {
                            entries.len() - step
                        },
                        |at| {
                            (at as isize + delta * step as isize).rem_euclid(entries.len() as isize)
                                as usize
                        },
                    );
                    entries[index]
                        .tab_stop
                        .then(|| entries[index].handle.upgrade())
                        .flatten()
                })
            }
        };
        if let Some(next) = next {
            self.focus(&next, cx);
        }
    }
}

pub(super) struct Entry {
    id: FocusId,
    handle: WeakFocusHandle,
    parent: Option<FocusId>,
    tab_index: isize,
    tab_stop: bool,
    owner: u64,
    order: usize,
}
#[derive(Default)]
pub(super) struct FocusState {
    pub active: Option<WeakFocusHandle>,
    pub generation: u64,
    pub managed: bool,
    pub keyboard_input: bool,
    pub default_prevented: bool,
    owners: BTreeMap<u64, Vec<Entry>>,
}
impl FocusState {
    pub fn active_id(&self) -> Option<FocusId> {
        self.active
            .as_ref()
            .and_then(WeakFocusHandle::upgrade)
            .map(|handle| handle.id())
    }
    pub fn set(&mut self, handle: Option<FocusHandle>) -> bool {
        self.managed = true;
        if self.active.as_ref().map(|handle| handle.id) == handle.as_ref().map(FocusHandle::id) {
            return false;
        }
        self.active = handle.as_ref().map(FocusHandle::downgrade);
        self.generation = self.generation.wrapping_add(1);
        true
    }
    fn entry(&self, id: FocusId) -> Option<&Entry> {
        self.owners
            .values()
            .flat_map(|entries| entries.iter())
            .find(|entry| entry.id == id)
    }
    fn contains(&self, parent: FocusId, mut child: FocusId) -> bool {
        loop {
            if parent == child {
                return true;
            }
            let Some(next) = self.entry(child).and_then(|entry| entry.parent) else {
                return false;
            };
            child = next;
        }
    }
    pub fn update_owner(&mut self, owner: u64, hits: &[Hit]) {
        let mut fresh = self.owners.remove(&owner).unwrap_or_default();
        let active = self.active.as_ref().map(|handle| handle.id);
        let lost = active.is_some_and(|id| fresh.iter().any(|entry| entry.id == id))
            && !hits
                .iter()
                .any(|hit| hit.visible && hit.focus.as_ref().map(FocusHandle::id) == active);
        let mut restore = Vec::new();
        if lost {
            let mut at = active;
            while let Some(parent) = at
                .and_then(|id| fresh.iter().find(|entry| entry.id == id))
                .and_then(|entry| entry.parent)
            {
                restore.push(parent);
                at = Some(parent);
            }
        }
        fresh.clear();
        for (order, hit) in hits.iter().enumerate() {
            let Some(handle) = &hit.focus else {
                continue;
            };
            let tab_index = hit
                .keyboard
                .as_ref()
                .and_then(|keyboard| keyboard.tab_index)
                .unwrap_or(handle.tab_index);
            let tab_stop = hit
                .keyboard
                .as_ref()
                .and_then(|keyboard| keyboard.tab_stop)
                .unwrap_or(handle.tab_stop);
            if !hit.visible {
                continue;
            }
            let mut parent = hit.parent;
            let mut ancestor = None;
            while let Some(index) = parent {
                let candidate = &hits[index];
                if let Some(handle) = candidate.focus.as_ref() {
                    ancestor = Some(handle.id());
                    break;
                }
                parent = candidate.parent;
            }
            assert!(
                !fresh.iter().any(|entry| entry.id == handle.id())
                    && self.entry(handle.id()).is_none(),
                "a focus handle was rendered more than once in one window"
            );
            handle.token.tab_index.set(tab_index);
            handle.token.tab_stop.set(tab_stop);
            fresh.push(Entry {
                id: handle.id(),
                handle: handle.downgrade(),
                parent: ancestor,
                tab_index,
                tab_stop,
                owner,
                order,
            });
        }
        if !fresh.is_empty() {
            self.owners.insert(owner, std::mem::take(&mut fresh));
        }
        if lost && active.is_some_and(|id| self.entry(id).is_none()) {
            let next = restore
                .into_iter()
                .find_map(|id| self.entry(id).and_then(|entry| entry.handle.upgrade()));
            self.set(next);
        }
    }
    pub fn remove_owner(&mut self, owner: u64) {
        self.update_owner(owner, &[]);
    }
}
