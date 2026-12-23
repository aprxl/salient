//! GPUI-shaped element composition rendered and measured by Atomos.
//!
//! Element descriptions are reconciled into Atomos's retained layout tree.
//! Document grids remain custom leaves: flexbox allocates their region, never
//! their individual cells. The same solved bounds drive paint and pointer hits.
mod animation;
mod box_geometry;
#[cfg(test)]
mod child_view_tests;
mod click;
mod context;
mod focus;
mod keyboard;
mod overlay;
pub mod skin;
mod style;
#[cfg(test)]
mod tests;
mod view;

pub use crate::layout::{Len, Rect as Bounds, TextStyle, auto, pct};
use crate::{
    layout::{Build, Layout, Measurer, NodeId, Style},
    renderer::{Alignment, ClipShape, Color, Layer, Rounding},
};
pub use animation::{Easing, Effect, Event, Transition};
pub use click::{
    ClickEvent, KeyboardButton, KeyboardClickEvent, MouseButton, MouseClickEvent, MouseDownEvent,
    MouseUpEvent, NavigationDirection,
};
pub use context::{App, Context, Entity, EntityId, WeakEntity};
pub use focus::{FocusHandle, FocusId, WeakFocusHandle, Window};
pub use keyboard::{
    DispatchPhase, KeyDispatchResult, KeyDownEvent, KeyUpEvent, Keystroke, Modifiers,
};
pub use overlay::Overlay;
use std::{borrow::Cow, collections::HashMap, rc::Rc, time::Duration};
pub use style::{StyleProperty, StyleRefinement, Styled};
pub use view::{AnyView, ViewElement};

pub fn px(value: f32) -> Len {
    Len::Px(value)
}
pub fn relative(value: f32) -> Len {
    Len::Pct(value)
}

/// Declarative identity. Named and tuple IDs are process-local layout keys;
/// interaction state itself is keyed by the retained node and its generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ElementId(u64);
impl ElementId {
    pub fn value(self) -> u64 {
        self.0
    }
    fn hashed(value: impl std::hash::Hash) -> Self {
        use std::hash::Hasher;
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        value.hash(&mut hash);
        Self(hash.finish().max(1))
    }
}
impl From<u64> for ElementId {
    fn from(value: u64) -> Self {
        Self(value)
    }
}
impl From<usize> for ElementId {
    fn from(value: usize) -> Self {
        Self(value as u64)
    }
}
impl From<u32> for ElementId {
    fn from(value: u32) -> Self {
        Self(value as u64)
    }
}
impl From<i32> for ElementId {
    fn from(value: i32) -> Self {
        assert!(value >= 0, "element IDs must be non-negative");
        Self(value as u64)
    }
}
impl From<&str> for ElementId {
    fn from(value: &str) -> Self {
        Self::hashed(("name", value))
    }
}
impl From<String> for ElementId {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}
impl<T: std::hash::Hash> From<(&str, T)> for ElementId {
    fn from(value: (&str, T)) -> Self {
        Self::hashed(("scoped", value))
    }
}
pub const fn rgb(value: u32) -> Color {
    Color::rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}
pub const fn red() -> Color {
    rgb(0xff0000)
}
pub const fn green() -> Color {
    rgb(0x008000)
}
pub const fn blue() -> Color {
    rgb(0x0000ff)
}
pub const fn yellow() -> Color {
    rgb(0xffff00)
}
pub const fn black() -> Color {
    rgb(0)
}
pub const fn white() -> Color {
    rgb(0xffffff)
}

/// Render views describe elements; the window/input lifecycle remains Atomos's.
pub trait Render: 'static + Sized {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement;
}
#[derive(Clone, Debug)]
pub struct Appearance {
    pub background: Option<Color>,
    pub border: Option<Color>,
    pub rounding: Rounding,
    pub opacity: f32,
    pub shadow: f32,
    pub text_size: Option<f32>,
    pub text_color: Option<Color>,
    pub bold: Option<bool>,
    pub clip: bool,
    pub visibility: Option<bool>,
    pub text_wrap: Option<bool>,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            background: None,
            border: None,
            rounding: Rounding::NONE,
            opacity: 1.0,
            shadow: 0.0,
            text_size: None,
            text_color: None,
            bold: None,
            clip: false,
            visibility: None,
            text_wrap: None,
        }
    }
}

pub struct Div<'a> {
    paint_offset: (f32, f32),
    paint_clip: Option<Bounds>,
    style: Style,
    look: Appearance,
    id: u64,
    children: Vec<Element<'a>>,
    effects: Vec<(Event, Effect, Transition)>,
    click: Option<u64>,
    listeners: Vec<Listener>,
    keyboard: Option<Rc<keyboard::Keyboard>>,
    hover_style: Option<Box<StyleRefinement>>,
    active_style: Option<Box<StyleRefinement>>,
    focus_style: Option<Box<StyleRefinement>>,
    in_focus_style: Option<Box<StyleRefinement>>,
    focus_visible_style: Option<Box<StyleRefinement>>,
}

pub fn div<'a>() -> Div<'a> {
    Div {
        paint_clip: None,
        paint_offset: (0., 0.),
        style: Style::row().display_block().relative(),
        look: Appearance {
            opacity: 1.0,
            ..Appearance::default()
        },
        id: 0,
        children: Vec::new(),
        effects: Vec::new(),
        click: None,
        listeners: Vec::new(),
        keyboard: None,
        hover_style: None,
        active_style: None,
        focus_style: None,
        in_focus_style: None,
        focus_visible_style: None,
    }
}

pub trait ParentElement: Sized {
    fn children_mut(&mut self) -> &mut Vec<Element<'static>>;
    fn child(mut self, child: impl IntoElement) -> Self {
        self.children_mut().push(child.into_element());
        self
    }
    fn children(mut self, children: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.children_mut()
            .extend(children.into_iter().map(IntoElement::into_element));
        self
    }
}
impl ParentElement for Div<'static> {
    fn children_mut(&mut self) -> &mut Vec<Element<'static>> {
        &mut self.children
    }
}

impl<'a> Div<'a> {
    /// Translate painting only. Layout, focus and hit boxes remain at the target.
    pub fn paint_offset(mut self, x: f32, y: f32) -> Self {
        self.paint_offset = (x, y);
        self
    }
    /// Clip painting in window coordinates without changing layout or input.
    pub fn paint_clip(mut self, bounds: Bounds) -> Self {
        self.paint_clip = Some(bounds);
        self
    }

    /// Borrowed canvases/text are consumed during this draw only. Stateful
    /// Render views use owned child/children descriptions instead.
    pub fn child_borrowed(mut self, child: impl IntoBorrowedElement<'a>) -> Self {
        self.children.push(child.into_borrowed_element());
        self
    }
    pub fn children_borrowed(
        mut self,
        children: impl IntoIterator<Item = impl IntoBorrowedElement<'a>>,
    ) -> Self {
        self.children.extend(
            children
                .into_iter()
                .map(IntoBorrowedElement::into_borrowed_element),
        );
        self
    }
    pub fn id(mut self, id: impl Into<ElementId>) -> Self {
        let id = id.into().value();
        assert_ne!(id, 0, "zero is reserved for positional elements");
        self.id = id;
        self
    }
    pub fn hover(mut self, refine: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        self.hover_style = Some(Box::new(refine(StyleRefinement::default())));
        self
    }
    pub fn active(mut self, refine: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        self.active_style = Some(Box::new(refine(StyleRefinement::default())));
        self
    }
    /// Apply style while this element is focused.
    pub fn focus(mut self, refine: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        self.focus_style = Some(Box::new(refine(StyleRefinement::default())));
        self
    }
    /// Apply style to a focusable element inside the focused region (including itself).
    pub fn in_focus(mut self, refine: impl FnOnce(StyleRefinement) -> StyleRefinement) -> Self {
        self.in_focus_style = Some(Box::new(refine(StyleRefinement::default())));
        self
    }
    /// Apply style while focused and the most recent input was from the keyboard.
    pub fn focus_visible(
        mut self,
        refine: impl FnOnce(StyleRefinement) -> StyleRefinement,
    ) -> Self {
        self.focus_visible_style = Some(Box::new(refine(StyleRefinement::default())));
        self
    }
    fn has_refinements(&self) -> bool {
        self.hover_style.is_some()
            || self.active_style.is_some()
            || self.focus_style.is_some()
            || self.in_focus_style.is_some()
            || self.focus_visible_style.is_some()
    }
    pub fn on_action(mut self, action: u64) -> Self {
        self.click = Some(action);
        self
    }
    /// A primary click listener. Mouse clicks bubble; keyboard clicks activate
    /// the focused control. Use Context::listener to update view state.
    pub fn on_click(self, listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.listen(Event::Click, move |response, window, cx| {
            if let Some(event) = response
                .click
                .as_deref()
                .filter(|event| event.standard_click())
            {
                listener(event, window, cx);
            }
        })
    }
    /// A non-primary mouse activation; keyboard activation remains primary.
    pub fn on_aux_click(
        self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let mut element = self.listen(Event::Click, move |response, window, cx| {
            if let Some(event) = response
                .click
                .as_deref()
                .filter(|event| !event.standard_click())
            {
                listener(event, window, cx);
            }
        });
        element
            .listeners
            .last_mut()
            .expect("aux click listener")
            .keyboard_activation = false;
        element
    }
    /// Attach a listener to a lifecycle or interaction event. Visual effects
    /// remain independently configurable through on_event.
    pub fn listen(
        mut self,
        event: Event,
        listener: impl Fn(&Response, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.listeners.push(Listener {
            event,
            callback: Rc::new(listener),
            keyboard_activation: event == Event::Click,
        });
        self
    }
    pub fn on_hover(self, listener: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        let listener = Rc::new(listener);
        let enter = listener.clone();
        self.listen(Event::Hover, move |_, window, cx| enter(&true, window, cx))
            .listen(Event::Leave, move |_, window, cx| {
                listener(&false, window, cx)
            })
    }
    pub fn on_event(mut self, event: Event, effect: Effect, transition: Transition) -> Self {
        self.effects.push((event, effect, transition));
        self
    }
    pub fn when(self, condition: bool, apply: impl FnOnce(Self) -> Self) -> Self {
        if condition { apply(self) } else { self }
    }
    pub fn when_some<T>(self, value: Option<T>, apply: impl FnOnce(Self, T) -> Self) -> Self {
        match value {
            Some(value) => apply(self, value),
            None => self,
        }
    }
}

pub type CanvasPaint<'a> = dyn Fn(Bounds, Effect, &Layer) + 'a;

pub enum Element<'a> {
    View(ViewElement),
    Div(Div<'a>),
    Text(Cow<'a, str>),
    Canvas {
        style: Style,
        paint: Box<CanvasPaint<'a>>,
    },
}

/// The public GPUI-style conversion yields an owned frame description.
/// A Render implementation can use -> impl IntoElement without lifetimes.
pub trait IntoElement: Sized {
    fn into_element(self) -> Element<'static>;
}
impl IntoElement for Element<'static> {
    fn into_element(self) -> Element<'static> {
        self
    }
}
impl IntoElement for Div<'static> {
    fn into_element(self) -> Element<'static> {
        Element::Div(self)
    }
}
impl IntoElement for &'static str {
    fn into_element(self) -> Element<'static> {
        Element::Text(Cow::Borrowed(self))
    }
}
impl IntoElement for String {
    fn into_element(self) -> Element<'static> {
        Element::Text(Cow::Owned(self))
    }
}
impl IntoElement for Cow<'static, str> {
    fn into_element(self) -> Element<'static> {
        Element::Text(self)
    }
}

/// Low-level frame-scoped conversion for borrowed buffer/canvas projections.
/// It does not impose a static snapshot or clone the document being painted.
pub trait IntoBorrowedElement<'a>: Sized {
    fn into_borrowed_element(self) -> Element<'a>;
}
impl<'a> IntoBorrowedElement<'a> for Element<'a> {
    fn into_borrowed_element(self) -> Element<'a> {
        self
    }
}
impl<'a> IntoBorrowedElement<'a> for Div<'a> {
    fn into_borrowed_element(self) -> Element<'a> {
        Element::Div(self)
    }
}
impl<'a> IntoBorrowedElement<'a> for &'a str {
    fn into_borrowed_element(self) -> Element<'a> {
        Element::Text(Cow::Borrowed(self))
    }
}
impl<'a> IntoBorrowedElement<'a> for String {
    fn into_borrowed_element(self) -> Element<'a> {
        Element::Text(Cow::Owned(self))
    }
}
impl<'a> IntoBorrowedElement<'a> for Cow<'a, str> {
    fn into_borrowed_element(self) -> Element<'a> {
        Element::Text(self)
    }
}

pub fn canvas<'a>(style: Style, paint: impl Fn(Bounds, Effect, &Layer) + 'a) -> Element<'a> {
    Element::Canvas {
        style,
        paint: Box::new(paint),
    }
}

type EventCallback = dyn Fn(&Response, &mut Window, &mut App);
#[derive(Clone)]
struct Listener {
    event: Event,
    callback: Rc<EventCallback>,
    keyboard_activation: bool,
}
struct PendingCallback {
    node: NodeId,
    group: u64,
    response: Response,
    callback: Rc<EventCallback>,
}

#[derive(Clone)]
struct ImplicitFocus {
    handle: FocusHandle,
    legacy: bool,
}
#[derive(Clone)]
struct Hit {
    id: u64,
    node: NodeId,
    view: Option<EntityId>,
    parent: Option<usize>,
    bounds: Bounds,
    visible: bool,
    clip: Option<usize>,
    effects: Vec<(Event, Effect, Transition)>,
    click: Option<u64>,
    listeners: Vec<Listener>,
    keyboard: Option<Rc<keyboard::Keyboard>>,
    focus: Option<FocusHandle>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub id: u64,
    pub view: Option<EntityId>,
    pub event: Event,
    pub action: Option<u64>,
    pub position: Option<(f32, f32)>,
    pub time: Duration,
    pub click: Option<Rc<ClickEvent>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayoutStats {
    pub nodes: usize,
    pub solves: u32,
    pub moved: usize,
}
impl Response {
    pub fn is_in<T>(&self, view: &Entity<T>, id: impl Into<ElementId>) -> bool {
        self.view == Some(view.entity_id()) && self.is(id)
    }
    pub fn is(&self, id: impl Into<ElementId>) -> bool {
        self.id == id.into().value()
    }
}

pub struct Ui {
    layout: Layout,
    nodes: Vec<NodeId>,
    hits: Vec<Hit>,
    clips: Vec<HitClip>,
    motions: HashMap<NodeId, animation::Motion>,
    looks: HashMap<NodeId, Appearance>,
    hovered: Vec<NodeId>,
    hover_scratch: Vec<NodeId>,
    rehit_changed: bool,
    input_redraw: bool,
    pressed: Vec<NodeId>,
    mouse_press: Option<MouseDownEvent>,
    keyboard_press: Option<click::KeyboardPress>,
    focused: Option<NodeId>,
    ui_id: u64,
    focus_handles: HashMap<NodeId, ImplicitFocus>,
    focus_window: std::rc::Weak<std::cell::RefCell<focus::FocusState>>,
    responses: Vec<Response>,
    pending: Vec<PendingCallback>,
    event_group: u64,
    pointer: Option<(f32, f32)>,
    reduced_motion: bool,
    scale: f32,
}

impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}
impl Ui {
    pub fn layout_stats(&self) -> LayoutStats {
        LayoutStats {
            nodes: self.layout.len(),
            solves: self.layout.solves(),
            moved: self.layout.moved_count(),
        }
    }
    pub fn new() -> Self {
        Self {
            layout: Layout::new(),
            nodes: Vec::new(),
            hits: Vec::new(),
            clips: Vec::new(),
            motions: HashMap::new(),
            looks: HashMap::new(),
            hovered: Vec::new(),
            hover_scratch: Vec::new(),
            rehit_changed: false,
            input_redraw: false,
            pressed: Vec::new(),
            mouse_press: None,
            keyboard_press: None,
            focused: None,
            ui_id: EntityId::next().value(),
            focus_handles: HashMap::new(),
            focus_window: std::rc::Weak::new(),
            responses: Vec::new(),
            pending: Vec::new(),
            event_group: 0,
            pointer: None,
            reduced_motion: false,
            scale: 1.0,
        }
    }
    pub fn bounds(&self, id: impl Into<ElementId>) -> Option<Bounds> {
        let id = id.into().value();
        self.hits
            .iter()
            .find(|hit| hit.id == id && hit.visible)
            .map(|hit| hit.bounds)
    }
    /// Find an element inside a particular child view's namespace.
    pub fn bounds_in<T>(&self, view: &Entity<T>, id: impl Into<ElementId>) -> Option<Bounds> {
        let id = id.into().value();
        self.hits
            .iter()
            .find(|hit| hit.view == Some(view.entity_id()) && hit.id == id && hit.visible)
            .map(|hit| hit.bounds)
    }
    pub fn clear(&mut self) {
        self.unregister_focus();
        self.layout.build(|_| {});
        self.nodes.clear();
        self.hits.clear();
        self.clips.clear();
        self.motions.clear();
        self.focus_handles.clear();
        self.looks.clear();
        self.responses.clear();
        self.pending.clear();
        self.pointer = None;
        self.hovered.clear();
        self.hover_scratch.clear();
        self.rehit_changed = false;
        self.input_redraw = false;
        self.pressed.clear();
        self.mouse_press = None;
        self.keyboard_press = None;
        self.focused = None;
    }
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        if reduced {
            for motion in self.motions.values_mut() {
                motion.finish();
            }
        }
        self.reduced_motion = reduced;
    }
    pub fn responses(&mut self) -> impl Iterator<Item = Response> + '_ {
        self.responses.drain(..)
    }
    /// Dispatch after input and before rebuilding the tree. Queued callbacks
    /// keep the handlers of the painted frame, never those of a replacement
    /// node. Removing a node cancels its pending callbacks.
    pub fn dispatch_events(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let mut pending = std::mem::take(&mut self.pending);
        let mut group = None;
        for event in pending.drain(..) {
            if group != Some(event.group) {
                cx.begin_event();
                window.begin_event();
                group = Some(event.group);
            }
            if !cx.propagation_stopped() && self.hits.iter().any(|hit| hit.node == event.node) {
                (event.callback)(&event.response, window, cx);
            }
        }
        self.pending = pending;
        cx.take_redraw() | std::mem::take(&mut self.input_redraw)
    }
    pub fn animated(&self, now: Duration) -> bool {
        self.motions
            .values()
            .any(|m| m.active(now, self.reduced_motion))
    }
    /// Keep an exiting element rendered until its transition is finished, then
    /// remove it. The host can drive custom events through this same entry point.
    pub fn trigger(&mut self, id: impl Into<ElementId>, event: Event, now: Duration) {
        let id = id.into().value();
        if let Some(node) = self.hits.iter().find(|h| h.id == id).map(|h| h.node) {
            self.emit(node, event, now);
        }
    }
    pub fn trigger_in<T>(
        &mut self,
        view: &Entity<T>,
        id: impl Into<ElementId>,
        event: Event,
        now: Duration,
    ) {
        let id = id.into().value();
        if let Some(node) = self
            .hits
            .iter()
            .find(|hit| hit.view == Some(view.entity_id()) && hit.id == id)
            .map(|hit| hit.node)
        {
            self.emit(node, event, now);
        }
    }
    fn next_event_group(&mut self) -> u64 {
        self.event_group = self.event_group.wrapping_add(1);
        self.event_group
    }
    fn emit(&mut self, node: NodeId, event: Event, now: Duration) {
        let group = self.next_event_group();
        let click = (event == Event::Click).then(|| {
            let bounds = self
                .hits
                .iter()
                .find(|hit| hit.node == node)
                .map_or_else(Bounds::default, |hit| hit.bounds);
            Rc::new(ClickEvent::Keyboard(KeyboardClickEvent {
                button: KeyboardButton::Enter,
                bounds,
            }))
        });
        self.emit_in_group(node, event, now, group, click);
    }
    fn emit_bubble(&mut self, nodes: &[NodeId], event: Event, now: Duration) {
        let group = self.next_event_group();
        for node in nodes.iter().rev().copied() {
            self.emit_in_group(node, event, now, group, None);
        }
    }
    fn emit_in_group(
        &mut self,
        node: NodeId,
        event: Event,
        now: Duration,
        group: u64,
        click: Option<Rc<ClickEvent>>,
    ) {
        if let Some(hit) = self.hits.iter().find(|h| h.node == node) {
            if let Some((_, effect, timing)) =
                hit.effects.iter().rev().find(|(kind, _, _)| *kind == event)
            {
                if event == Event::Enter {
                    self.motions
                        .insert(node, animation::Motion::enter(*effect, now, *timing));
                } else {
                    self.motions
                        .entry(node)
                        .or_default()
                        .retarget(*effect, now, *timing);
                }
            }
            let response = Response {
                id: hit.id,
                view: hit.view,
                event,
                action: if click.as_deref().is_some_and(ClickEvent::standard_click) {
                    hit.click
                } else {
                    None
                },
                position: click
                    .as_deref()
                    .map_or(self.pointer, ClickEvent::mouse_position),
                time: now,
                click,
            };
            for listener in hit
                .listeners
                .iter()
                .filter(|listener| listener.event == event)
            {
                self.pending.push(PendingCallback {
                    node,
                    group,
                    response: response.clone(),
                    callback: listener.callback.clone(),
                });
            }
            self.responses.push(response);
        }
    }
    fn emit_click(&mut self, node: NodeId, click: ClickEvent, now: Duration) {
        let group = self.next_event_group();
        self.emit_in_group(node, Event::Click, now, group, Some(Rc::new(click)));
    }
    fn note_pointer_input(&mut self) {
        if let Some(state) = self.focus_window.upgrade() {
            self.input_redraw |= std::mem::replace(&mut state.borrow_mut().keyboard_input, false);
        }
    }
    pub fn pointer_move(&mut self, point: Option<(f32, f32)>, now: Duration) {
        // Layout re-hits the same point: only physical motion changes modality.
        if self.pointer != point {
            self.note_pointer_input();
        }
        self.pointer = point;
        let mut next = std::mem::take(&mut self.hover_scratch);
        next.clear();
        if let Some(point) = point {
            let mut at = self.hits.iter().rposition(|h| {
                h.visible && h.bounds.contains(point) && clips_contain(&self.clips, h.clip, point)
            });
            while let Some(index) = at {
                let hit = &self.hits[index];
                next.push(hit.node);
                at = hit.parent;
            }
            next.reverse();
        }
        if next != self.hovered {
            let old = std::mem::replace(&mut self.hovered, next);
            for node in old.iter().rev().copied() {
                if !self.hovered.contains(&node) {
                    self.emit(node, Event::Leave, now);
                }
            }
            for index in 0..self.hovered.len() {
                let node = self.hovered[index];
                if !old.contains(&node) {
                    self.emit(node, Event::Hover, now);
                }
            }
            self.hover_scratch = old;
        } else {
            self.hover_scratch = next;
        }
        self.hover_scratch.clear();
    }
    /// Convenience primary-button input without native modifiers/click-count data.
    pub fn pointer_down(&mut self, now: Duration) {
        self.pointer_down_with_modifiers(Modifiers::none(), now);
    }
    pub fn pointer_down_with_modifiers(&mut self, modifiers: Modifiers, now: Duration) {
        if let Some(position) = self.pointer {
            self.mouse_down(
                &MouseDownEvent {
                    position,
                    modifiers,
                    click_count: 1,
                    ..Default::default()
                },
                now,
            );
        } else {
            self.cancel_pointer(now);
        }
    }
    pub fn mouse_down(&mut self, event: &MouseDownEvent, now: Duration) {
        self.note_pointer_input();
        self.pointer_move(Some(event.position), now);
        self.mouse_press = Some(*event);
        self.pressed.clone_from(&self.hovered);
        if event.is_focusing()
            && let Some(node) = self.hovered.iter().rev().find_map(|node| {
                self.hits
                    .iter()
                    .find(|hit| hit.node == *node && hit.visible && hit.focus.is_some())
                    .map(|hit| hit.node)
            })
        {
            self.request_node_focus(Some(node), now);
        }
        let nodes = self.pressed.clone();
        self.emit_bubble(&nodes, Event::Press, now);
    }
    /// Convenience release corresponding to pointer_down.
    pub fn pointer_up(&mut self, now: Duration) {
        self.pointer_up_with_modifiers(Modifiers::none(), now);
    }
    pub fn pointer_up_with_modifiers(&mut self, modifiers: Modifiers, now: Duration) {
        if let Some(position) = self.pointer {
            self.mouse_up(
                &MouseUpEvent {
                    position,
                    modifiers,
                    click_count: 1,
                    ..Default::default()
                },
                now,
            );
        } else {
            self.cancel_pointer(now);
        }
    }
    pub fn mouse_up(&mut self, event: &MouseUpEvent, now: Duration) {
        self.note_pointer_input();
        self.pointer_move(Some(event.position), now);
        if !self
            .mouse_press
            .as_ref()
            .is_some_and(|down| down.button == event.button)
        {
            return;
        }
        let down = self.mouse_press.take().expect("matching mouse down");
        let released = std::mem::take(&mut self.pressed);
        self.emit_bubble(&released, Event::Release, now);
        let group = self.next_event_group();
        let click = Rc::new(ClickEvent::Mouse(MouseClickEvent { down, up: *event }));
        for node in released.into_iter().rev() {
            if self.hovered.contains(&node) {
                self.emit_in_group(node, Event::Click, now, group, Some(click.clone()));
            }
        }
    }
    fn cancel_pointer(&mut self, now: Duration) {
        self.note_pointer_input();
        self.mouse_press = None;
        let released = std::mem::take(&mut self.pressed);
        self.emit_bubble(&released, Event::Release, now);
    }
    pub fn deactivate(&mut self, now: Duration) {
        self.keyboard_press = None;
        self.pointer_move(None, now);
        self.pointer_up(now);
        self.focus_node(None, now);
    }
    pub fn focus(&mut self, id: Option<u64>, now: Duration) {
        let node = id.and_then(|id| {
            self.hits
                .iter()
                .find(|h| h.id == id && h.visible)
                .map(|h| h.node)
        });
        self.request_node_focus(node, now);
    }
    pub fn focus_in<T>(&mut self, view: &Entity<T>, id: impl Into<ElementId>, now: Duration) {
        let id = id.into().value();
        let node = self
            .hits
            .iter()
            .find(|hit| hit.view == Some(view.entity_id()) && hit.id == id && hit.visible)
            .map(|hit| hit.node);
        self.request_node_focus(node, now);
    }
    fn request_node_focus(&mut self, node: Option<NodeId>, now: Duration) {
        let handle = node.and_then(|node| {
            let hit = self.hits.iter_mut().find(|hit| hit.node == node)?;
            if hit.focus.is_none() {
                let entry = self
                    .focus_handles
                    .entry(node)
                    .or_insert_with(|| ImplicitFocus {
                        handle: FocusHandle::new(),
                        legacy: true,
                    });
                entry.legacy = true;
                hit.focus = Some(entry.handle.clone());
            }
            hit.focus.clone()
        });
        if let Some(state) = self.focus_window.upgrade() {
            let mut state = state.borrow_mut();
            state.set(handle);
            state.update_owner(self.ui_id, &self.hits);
        }
        self.focus_node(node, now);
    }
    fn focus_node(&mut self, node: Option<NodeId>, now: Duration) {
        if node != self.focused {
            self.keyboard_press = None;
            if let Some(old) = self.focused.take() {
                self.emit(old, Event::Blur, now);
            }
            self.focused = node;
            if let Some(node) = node {
                self.emit(node, Event::Focus, now);
            }
        }
    }

    /// Reconcile and solve independently of painting, so layout tests need no GPU.
    pub fn layout(
        &mut self,
        root: &Element<'_>,
        bounds: Bounds,
        text: &TextStyle,
        measure: &dyn Measurer,
    ) {
        self.layout_at(root, bounds, text, measure, Duration::ZERO);
    }

    pub fn layout_with_context<'a>(
        &mut self,
        root: impl IntoBorrowedElement<'a>,
        window: &mut Window,
        text: &TextStyle,
        measure: &dyn Measurer,
        cx: &mut App,
    ) -> bool {
        self.bind_window(window);
        self.sync_focus(window.elapsed);
        let notified = self.dispatch_events(window, cx);
        let mut root = root.into_borrowed_element();
        view::expand(&mut root, window, cx);
        self.layout_at(&root, window.bounds, text, measure, window.elapsed);
        let redraw = cx.take_redraw();
        notified || redraw || self.rehit_changed
    }
    pub fn layout_view<V: Render>(
        &mut self,
        view: &Entity<V>,
        window: &mut Window,
        text: &TextStyle,
        measure: &dyn Measurer,
        cx: &mut App,
    ) -> bool {
        self.layout_with_context(view.clone(), window, text, measure, cx)
    }

    /// Timed layout/hit geometry, independent of GPU painting. Event bounds use
    /// the same snapped visual offset as the painter at this frame's timestamp.
    pub fn layout_at(
        &mut self,
        root: &Element<'_>,
        bounds: Bounds,
        text: &TextStyle,
        measure: &dyn Measurer,
        now: Duration,
    ) {
        let scale = measure.scale_factor();
        if scale.is_finite() && scale > 0.0 {
            self.scale = scale;
        }
        self.nodes.clear();
        let placeholder = self.layout.root();
        let nodes = &mut self.nodes;
        self.looks.clear();
        let mut styles = ResolvedStyles {
            hovered: &self.hovered,
            pressed: &self.pressed,
            focused: self.focused,
            within_focused: false,
            keyboard_input: self
                .focus_window
                .upgrade()
                .is_some_and(|state| state.borrow().keyboard_input),
            focus_handles: &mut self.focus_handles,
            managed_focus: self.focus_window.upgrade().and_then(|state| {
                let state = state.borrow();
                state.managed.then(|| state.active_id())
            }),
            looks: &mut self.looks,
        };
        self.layout
            .build(|b| describe(root, b, text, nodes, placeholder, &mut styles, None));
        self.layout.compute(bounds, measure);
        self.refresh_hits(root, now);
        self.register_focus();
        let focus_changed = self.sync_focus(now);
        // A layout can move under a stationary pointer. Re-hit before accepting
        // a release, so it cannot activate a child that moved away.
        let responses = self.responses.len();
        self.pointer_move(self.pointer, now);
        self.rehit_changed = focus_changed || self.responses.len() != responses;
        if self.rehit_changed {
            self.refresh_hits(root, now);
        }
    }

    fn refresh_hits(&mut self, root: &Element<'_>, now: Duration) {
        self.hits.clear();
        self.clips.clear();
        HitGeometry {
            layout: &self.layout,
            nodes: &self.nodes,
            motions: &self.motions,
            looks: &self.looks,
            focus_handles: &self.focus_handles,
            now,
            reduced: self.reduced_motion,
            scale: self.scale,
        }
        .collect(
            root,
            &mut 0,
            HitScope::default(),
            &mut self.hits,
            &mut self.clips,
        );
        self.motions
            .retain(|node, _| self.hits.iter().any(|h| h.node == *node));
        self.focus_handles.retain(|node, entry| {
            self.hits.iter().any(|hit| {
                hit.node == *node
                    && hit
                        .focus
                        .as_ref()
                        .is_some_and(|handle| handle.id() == entry.handle.id())
            })
        });
        self.pending
            .retain(|event| self.hits.iter().any(|hit| hit.node == event.node));
        if self.keyboard_press.is_some_and(|press| {
            !self
                .hits
                .iter()
                .any(|hit| hit.node == press.node && hit.visible)
        }) {
            self.keyboard_press = None;
        }
        self.hovered
            .retain(|node| self.hits.iter().any(|h| h.node == *node));
        self.pressed
            .retain(|node| self.hits.iter().any(|h| h.node == *node));
        if self
            .focused
            .is_some_and(|node| !self.hits.iter().any(|h| h.node == node))
        {
            self.focused = None;
        }
    }
    pub fn draw<'a>(
        &mut self,
        root: impl IntoBorrowedElement<'a>,
        bounds: Bounds,
        text: TextStyle,
        layer: &Layer,
        now: Duration,
    ) -> bool {
        let mut window = Window::new(bounds, layer.scale_factor(), now);
        self.draw_with_context(root, text, layer, &mut window, &mut App::default())
    }

    pub fn draw_with_context<'a>(
        &mut self,
        root: impl IntoBorrowedElement<'a>,
        text: TextStyle,
        layer: &Layer,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        self.draw_in(root, window.bounds, text, layer, window, cx)
    }
    pub fn draw_in<'a>(
        &mut self,
        root: impl IntoBorrowedElement<'a>,
        bounds: Bounds,
        text: TextStyle,
        layer: &Layer,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        self.bind_window(window);
        self.sync_focus(window.elapsed);
        let notified = self.dispatch_events(window, cx);
        let mut root = root.into_borrowed_element();
        view::expand(&mut root, window, cx);
        let now = window.elapsed;
        let old: Vec<_> = self.hits.iter().map(|h| h.node).collect();
        self.layout_at(&root, bounds, &text, layer, now);
        let entering: Vec<_> = self
            .hits
            .iter()
            .filter(|h| !old.contains(&h.node))
            .map(|h| h.node)
            .collect();
        let new_entries = !entering.is_empty();
        for id in entering {
            self.emit(id, Event::Enter, now);
        }
        if new_entries {
            self.refresh_hits(&root, now);
        }
        let mut cursor = 0;
        paint(
            &root,
            &self.layout,
            &self.nodes,
            &mut cursor,
            &text,
            Effect::default(),
            true,
            &self.motions,
            &self.looks,
            now,
            self.reduced_motion,
            layer,
        );
        let entered = self.dispatch_events(window, cx);
        let redraw = cx.take_redraw();
        notified || entered || redraw || self.rehit_changed || self.animated(now)
    }
    pub fn draw_view<V: Render>(
        &mut self,
        view: &Entity<V>,
        window: &mut Window,
        text: TextStyle,
        layer: &Layer,
        cx: &mut App,
    ) -> bool {
        self.draw_with_context(view.clone(), text, layer, window, cx)
    }
}

fn anonymous_id(node: NodeId) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    node.hash(&mut hash);
    hash.finish()
}

fn text_for(look: &Appearance, inherited: &TextStyle) -> TextStyle {
    let mut text = inherited.clone();
    if let Some(size) = look.text_size {
        text.params.size = size;
    }
    if let Some(color) = &look.text_color {
        text.color = color.clone();
    }
    if let Some(bold) = look.bold {
        text.params.weight = if bold { 0.6 } else { 0.0 };
    }
    if let Some(wrap) = look.text_wrap {
        text.wrap = wrap;
    }
    text
}

fn descendants(element: &Element<'_>) -> usize {
    match element {
        Element::Div(div) => div
            .children
            .iter()
            .map(|child| 1 + descendants(child))
            .sum(),
        Element::View(view) => descendants(view.root()),
        _ => 0,
    }
}

struct ResolvedStyles<'a> {
    hovered: &'a [NodeId],
    pressed: &'a [NodeId],
    focused: Option<NodeId>,
    within_focused: bool,
    keyboard_input: bool,
    managed_focus: Option<Option<FocusId>>,
    focus_handles: &'a mut HashMap<NodeId, ImplicitFocus>,
    looks: &'a mut HashMap<NodeId, Appearance>,
}
impl ResolvedStyles<'_> {
    fn resolve(&mut self, div: &Div<'_>, node: NodeId) -> Style {
        let mut style = div.style.clone();
        if div
            .keyboard
            .as_ref()
            .is_some_and(|keyboard| keyboard.focusable && keyboard.focus.is_none())
        {
            self.focus_handles
                .entry(node)
                .or_insert_with(|| ImplicitFocus {
                    handle: FocusHandle::new(),
                    legacy: false,
                });
        }
        let handle = div
            .keyboard
            .as_ref()
            .and_then(|keyboard| keyboard.focus.as_ref())
            .or_else(|| self.focus_handles.get(&node).map(|entry| &entry.handle));
        let focused = self
            .managed_focus
            .map_or(self.focused == Some(node), |active| {
                active.is_some() && handle.map(FocusHandle::id) == active
            });
        // Resolve from the current declaration ancestry, not the previous hit tree:
        // first paint and reparenting must inherit focus without a stale frame.
        self.within_focused |= focused;
        if !div.has_refinements() {
            return style;
        }
        let mut look = div.look.clone();
        // GPUI order: base, in-focus, focus, focus-visible, hover, active.
        let hovered =
            self.hovered.contains(&node) && (!self.keyboard_input || self.pressed.contains(&node));
        for refinement in [
            (handle.is_some() && self.within_focused)
                .then_some(div.in_focus_style.as_deref())
                .flatten(),
            focused.then_some(div.focus_style.as_deref()).flatten(),
            (focused && self.keyboard_input)
                .then_some(div.focus_visible_style.as_deref())
                .flatten(),
            hovered.then_some(div.hover_style.as_deref()).flatten(),
            self.pressed
                .contains(&node)
                .then_some(div.active_style.as_deref())
                .flatten(),
        ]
        .into_iter()
        .flatten()
        {
            refinement.apply(&mut style, &mut look);
        }
        self.looks.insert(node, look);
        style
    }
}

fn describe(
    element: &Element<'_>,
    b: &mut Build<'_>,
    text: &TextStyle,
    nodes: &mut Vec<NodeId>,
    placeholder: NodeId,
    styles: &mut ResolvedStyles<'_>,
    scope: Option<u64>,
) {
    match element {
        Element::View(view) => describe(
            view.root(),
            b,
            text,
            nodes,
            placeholder,
            styles,
            Some(view.layout_id(scope)),
        ),
        Element::Div(div) => {
            let id = scope.map_or(div.id, |scope| {
                ElementId::hashed(("view-root", (scope, div.id))).value()
            });
            let position = nodes.len();
            nodes.push(placeholder);
            let ancestor_focused = styles.within_focused;
            let node = b.open_with_style(id, |node| styles.resolve(div, node));
            let text = text_for(styles.looks.get(&node).unwrap_or(&div.look), text);
            for child in &div.children {
                describe(child, b, &text, nodes, placeholder, styles, None);
            }
            styles.within_focused = ancestor_focused;
            b.close();
            nodes[position] = b.last().expect("described container");
        }
        Element::Text(value) => {
            b.text_with(Style::new().id(scope.unwrap_or(0)), text, value);
            nodes.push(b.last().expect("described text"));
        }
        Element::Canvas { style, .. } => {
            // Atomos treats boxes and custom leaves as the same reconcile
            // class. Closing an empty container explicitly prunes descendants
            // when a previous frame had a populated div in this slot.
            b.open(scope.map_or_else(|| style.clone(), |id| style.clone().id(id)));
            b.close();
            nodes.push(b.last().expect("described canvas"));
        }
    }
}

// Clip ancestry is retained as indices rather than cloned shape chains per
// hit. The rounded mask is the same one used by the painter's clip scope.
struct HitClip {
    bounds: Bounds,
    rounding: Rounding,
    parent: Option<usize>,
}
fn clips_contain(clips: &[HitClip], mut clip: Option<usize>, point: (f32, f32)) -> bool {
    while let Some(index) = clip {
        let mask = &clips[index];
        if !box_geometry::contains(mask.bounds, mask.rounding, point) {
            return false;
        }
        clip = mask.parent;
    }
    true
}
fn snapped(rect: Bounds, scale: f32) -> Bounds {
    let snap = |v: f32| (v * scale).round() / scale;
    let (x, y) = (snap(rect.x), snap(rect.y));
    Bounds::new(
        x,
        y,
        (snap(rect.right()) - x).max(0.0),
        (snap(rect.bottom()) - y).max(0.0),
    )
}

struct HitGeometry<'a> {
    layout: &'a Layout,
    nodes: &'a [NodeId],
    motions: &'a HashMap<NodeId, animation::Motion>,
    looks: &'a HashMap<NodeId, Appearance>,
    focus_handles: &'a HashMap<NodeId, ImplicitFocus>,
    now: Duration,
    reduced: bool,
    scale: f32,
}
#[derive(Clone, Copy)]
struct HitScope {
    clip: Option<usize>,
    parent: Option<usize>,
    view: Option<EntityId>,
    offset: (f32, f32),
    visible: bool,
}
impl Default for HitScope {
    fn default() -> Self {
        Self {
            clip: None,
            parent: None,
            view: None,
            offset: (0.0, 0.0),
            visible: true,
        }
    }
}
impl HitGeometry<'_> {
    fn collect(
        &self,
        element: &Element<'_>,
        cursor: &mut usize,
        mut scope: HitScope,
        hits: &mut Vec<Hit>,
        clips: &mut Vec<HitClip>,
    ) {
        if let Element::View(view) = element {
            scope.view = Some(view.view.entity_id());
            self.collect(view.root(), cursor, scope, hits, clips);
            return;
        }
        let node = self.nodes[*cursor];
        *cursor += 1;
        if self.layout.is_hidden(node) {
            *cursor += descendants(element);
            return;
        }
        if let Element::Div(div) = element {
            let look = self.looks.get(&node).unwrap_or(&div.look);
            let own = self.motions.get(&node).map_or(Effect::default(), |motion| {
                motion.sample(self.now, self.reduced)
            });
            scope.offset.0 += own.offset.0;
            scope.offset.1 += own.offset.1;
            scope.visible = look.visibility.unwrap_or(scope.visible);
            let base = self.layout.rect(node);
            let rect = snapped(
                Bounds::new(
                    base.x + scope.offset.0,
                    base.y + scope.offset.1,
                    base.width,
                    base.height,
                ),
                self.scale,
            );
            if look.clip {
                let index = clips.len();
                clips.push(HitClip {
                    bounds: rect,
                    rounding: box_geometry::clamped(look.rounding, rect),
                    parent: scope.clip,
                });
                scope.clip = Some(index);
            }
            if div.id != 0
                || div.click.is_some()
                || !div.effects.is_empty()
                || div.has_refinements()
                || !div.listeners.is_empty()
                || div.keyboard.is_some()
            {
                let id = if div.id != 0 {
                    div.id
                } else {
                    anonymous_id(node)
                };
                let index = hits.len();
                hits.push(Hit {
                    id,
                    node,
                    parent: scope.parent,
                    view: scope.view,
                    bounds: rect,
                    visible: scope.visible,
                    clip: scope.clip,
                    effects: div.effects.clone(),
                    click: div.click,
                    listeners: div.listeners.clone(),
                    keyboard: div.keyboard.clone(),
                    focus: div
                        .keyboard
                        .as_ref()
                        .and_then(|keyboard| keyboard.focus.clone())
                        .or_else(|| {
                            self.focus_handles
                                .get(&node)
                                .filter(|entry| {
                                    entry.legacy
                                        || div
                                            .keyboard
                                            .as_ref()
                                            .is_some_and(|keyboard| keyboard.focusable)
                                })
                                .map(|entry| entry.handle.clone())
                        }),
                });
                scope.parent = Some(index);
            }
            for child in &div.children {
                self.collect(child, cursor, scope, hits, clips);
            }
        }
    }
}

fn fade(color: &Color, opacity: f32) -> Color {
    let channel = |mut c: [u8; 4]| {
        c[3] = (c[3] as f32 * opacity.clamp(0.0, 1.0)).round() as u8;
        c
    };
    match color {
        Color::Solid(c) => Color::Solid(channel(*c)),
        Color::Gradient { stops, direction } => Color::Gradient {
            stops: stops.map(channel),
            direction: *direction,
        },
        Color::PerVertex(c) => Color::PerVertex(c.map(channel)),
    }
}

#[allow(clippy::too_many_arguments)]
fn paint(
    element: &Element<'_>,
    layout: &Layout,
    nodes: &[NodeId],
    cursor: &mut usize,
    text: &TextStyle,
    inherited: Effect,
    inherited_visible: bool,
    motions: &HashMap<NodeId, animation::Motion>,
    looks: &HashMap<NodeId, Appearance>,
    now: Duration,
    reduced: bool,
    layer: &Layer,
) {
    if let Element::Div(div) = element
        && let Some(bounds) = div.paint_clip
    {
        layer
            .with_clip(
                ClipShape::Rectangle {
                    top_left: bounds.position(),
                    size: bounds.size(),
                    rounding: Rounding::NONE,
                },
                |layer| {
                    paint_unclipped(
                        element,
                        layout,
                        nodes,
                        cursor,
                        text,
                        inherited,
                        inherited_visible,
                        motions,
                        looks,
                        now,
                        reduced,
                        layer,
                    )
                },
            )
            .expect("paint rectangle clip");
    } else {
        paint_unclipped(
            element,
            layout,
            nodes,
            cursor,
            text,
            inherited,
            inherited_visible,
            motions,
            looks,
            now,
            reduced,
            layer,
        );
    }
}
#[allow(clippy::too_many_arguments)]
fn paint_unclipped(
    element: &Element<'_>,
    layout: &Layout,
    nodes: &[NodeId],
    cursor: &mut usize,
    text: &TextStyle,
    inherited: Effect,
    inherited_visible: bool,
    motions: &HashMap<NodeId, animation::Motion>,
    looks: &HashMap<NodeId, Appearance>,
    now: Duration,
    reduced: bool,
    layer: &Layer,
) {
    if let Element::View(view) = element {
        paint(
            view.root(),
            layout,
            nodes,
            cursor,
            text,
            inherited,
            inherited_visible,
            motions,
            looks,
            now,
            reduced,
            layer,
        );
        return;
    }
    let node = nodes[*cursor];
    let mut rect = layout.rect(node);
    *cursor += 1;
    if layout.is_hidden(node) {
        *cursor += descendants(element);
        return;
    }
    let visible = match element {
        Element::Div(div) => looks
            .get(&node)
            .unwrap_or(&div.look)
            .visibility
            .unwrap_or(inherited_visible),
        _ => inherited_visible,
    };
    let mut effect = inherited;
    if let Element::Div(div) = element {
        let look = looks.get(&node).unwrap_or(&div.look);
        let own = motions
            .get(&node)
            .map_or(Effect::default(), |m| m.sample(now, reduced));
        effect.opacity *= own.opacity * look.opacity;
        effect.offset.0 += own.offset.0;
        effect.offset.1 += own.offset.1;
        effect.offset.0 += div.paint_offset.0;
        effect.offset.1 += div.paint_offset.1;
    }
    rect.x += effect.offset.0;
    rect.y += effect.offset.1;
    rect = snapped(rect, layer.scale_factor());
    match element {
        Element::Text(value) if visible => {
            if text.wrap {
                layer.draw_wrapped_text(
                    value,
                    rect.position(),
                    rect.width + 1.0 / layer.scale_factor(),
                    fade(&text.color, effect.opacity),
                    Alignment::TOP_LEFT,
                    text.font.clone(),
                    text.params,
                );
            } else {
                layer.draw_text(
                    value,
                    rect.position(),
                    fade(&text.color, effect.opacity),
                    Alignment::TOP_LEFT,
                    text.font.clone(),
                    text.params,
                );
            }
        }
        Element::Canvas { paint, .. } if visible => paint(rect, effect, layer),
        Element::Div(div) => {
            let look = looks.get(&node).unwrap_or(&div.look);
            let round = box_geometry::clamped(look.rounding, rect);
            if visible {
                if look.shadow > 0.0 {
                    for step in (1..=12).rev() {
                        let spread = look.shadow * step as f32 / 12.0;
                        let shadow = Bounds::new(
                            rect.x - spread,
                            rect.y - spread * 0.5,
                            rect.width + 2.0 * spread,
                            rect.height + 2.0 * spread,
                        );
                        layer.draw_rectangle(
                            shadow.position(),
                            shadow.size(),
                            fade(&Color::rgba(0, 0, 0, 3), effect.opacity),
                            box_geometry::clamped(box_geometry::spread(round, spread), shadow),
                        );
                    }
                }
                if let Some(color) = &look.background {
                    layer.draw_rectangle(
                        rect.position(),
                        rect.size(),
                        fade(color, effect.opacity),
                        round,
                    );
                }
            }
            let text = text_for(look, text);
            let mut children = |layer: &Layer| {
                for child in &div.children {
                    paint(
                        child, layout, nodes, cursor, &text, effect, visible, motions, looks, now,
                        reduced, layer,
                    );
                }
            };
            if look.clip {
                layer
                    .with_clip(
                        ClipShape::Rectangle {
                            top_left: rect.position(),
                            size: rect.size(),
                            rounding: round,
                        },
                        children,
                    )
                    .expect("rectangle clip");
            } else {
                children(layer);
            }
            // GPUI paints the border after the continuation/children.
            if visible && let Some(color) = &look.border {
                let mut inner = layout.padding_box(node);
                inner.x += effect.offset.0;
                inner.y += effect.offset.1;
                inner = snapped(inner, layer.scale_factor());
                box_geometry::border(rect, inner, round, fade(color, effect.opacity), layer);
            }
        }
        Element::Text(_) | Element::Canvas { .. } | Element::View(_) => {}
    }
}

pub mod prelude {
    pub use super::{IntoBorrowedElement, IntoElement, ParentElement, Styled};
}

#[cfg(test)]
mod keyboard_tests;

#[cfg(test)]
mod click_tests;

#[cfg(test)]
mod layout_parity_tests;

#[cfg(test)]
mod box_tests;
