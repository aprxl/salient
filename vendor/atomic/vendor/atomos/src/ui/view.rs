//! Stateful child views are transparent layout boundaries. Rendering produces
//! an owned frame description once; layout, hits and paint reuse that result.
use super::{
    App, Element, ElementId, Entity, EntityId, IntoBorrowedElement, IntoElement, Render, Window,
};
use std::{any::Any, cell::RefCell, rc::Rc};

#[derive(Clone)]
pub struct AnyView {
    id: EntityId,
    state: Rc<dyn Any>,
    render: fn(&AnyView, &mut Window, &mut App) -> Element<'static>,
}
impl std::fmt::Debug for AnyView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnyView")
            .field("entity_id", &self.id)
            .finish_non_exhaustive()
    }
}
impl AnyView {
    pub fn entity_id(&self) -> EntityId {
        self.id
    }
    pub fn downcast<T: 'static>(self) -> Result<Entity<T>, Self> {
        match self.state.clone().downcast::<RefCell<T>>() {
            Ok(state) => Ok(Entity { state, id: self.id }),
            Err(_) => Err(self),
        }
    }
    fn render(&self, window: &mut Window, cx: &mut App) -> Element<'static> {
        (self.render)(self, window, cx)
    }
}
impl<T: Render> From<Entity<T>> for AnyView {
    fn from(view: Entity<T>) -> Self {
        fn render<T: Render>(
            view: &AnyView,
            window: &mut Window,
            cx: &mut App,
        ) -> Element<'static> {
            let entity = view
                .clone()
                .downcast::<T>()
                .unwrap_or_else(|_| panic!("view render function and entity type disagree"));
            entity.update(cx, |view, cx| view.render(window, cx).into_element())
        }
        Self {
            id: view.id,
            state: view.state,
            render: render::<T>,
        }
    }
}

pub struct ViewElement {
    pub(super) view: AnyView,
    rendered: Option<Box<Element<'static>>>,
}
impl ViewElement {
    pub(super) fn root(&self) -> &Element<'static> {
        self.rendered
            .as_deref()
            .expect("child views require layout_with_context or draw_with_context")
    }
    pub(super) fn layout_id(&self, outer: Option<u64>) -> u64 {
        ElementId::hashed(("view-scope", (outer, self.view.id))).value()
    }
}
impl IntoElement for AnyView {
    fn into_element(self) -> Element<'static> {
        Element::View(ViewElement {
            view: self,
            rendered: None,
        })
    }
}
impl<T: Render> IntoElement for Entity<T> {
    fn into_element(self) -> Element<'static> {
        AnyView::from(self).into_element()
    }
}
impl<'a> IntoBorrowedElement<'a> for AnyView {
    fn into_borrowed_element(self) -> Element<'a> {
        self.into_element()
    }
}
impl<'a, T: Render> IntoBorrowedElement<'a> for Entity<T> {
    fn into_borrowed_element(self) -> Element<'a> {
        self.into_element()
    }
}

pub(super) fn expand(element: &mut Element<'_>, window: &mut Window, cx: &mut App) {
    fn visit(
        element: &mut Element<'_>,
        window: &mut Window,
        cx: &mut App,
        active: &mut Vec<EntityId>,
    ) {
        match element {
            Element::Div(div) => {
                for child in &mut div.children {
                    visit(child, window, cx, active);
                }
            }
            Element::View(view) => {
                let id = view.view.id;
                assert!(
                    !active.contains(&id),
                    "a child view contains itself or one of its ancestors"
                );
                active.push(id);
                let mut root = view.view.render(window, cx);
                visit(&mut root, window, cx, active);
                active.pop();
                view.rendered = Some(Box::new(root));
            }
            Element::Text(_) | Element::Canvas { .. } => {}
        }
    }
    visit(element, window, cx, &mut Vec::new());
}
