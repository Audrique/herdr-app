//! Materialization owns a single request's children, slots and live rendering authority.
mod callbacks;
mod children;
mod entities;
mod slots;
#[cfg(test)]
mod tests;

pub use callbacks::{ComponentCallback, ComponentDataCallback, ComponentElementCallback};
#[cfg(test)]
pub use entities::ComponentState;
pub use slots::ComponentElementFactory;

use super::{ComponentAppEffects, ComponentArgument, ComponentPayload, RecordedComponentMethod};
use gpui::{
    AnyElement, App, IntoElement, ParentElement, Refineable as _, StyleRefinement, Styled, Window,
};
use smallvec::SmallVec;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

type ResolveElement<'a> =
    dyn FnMut(u32, Option<&mut Window>, Option<&mut App>) -> anyhow::Result<AnyElement> + 'a;

struct ActiveCall<'a>(&'a Cell<bool>);

impl<'a> ActiveCall<'a> {
    fn enter(flag: &'a Cell<bool>, message: &'static str) -> anyhow::Result<Self> {
        anyhow::ensure!(!flag.replace(true), message);
        Ok(Self(flag))
    }
}

impl Drop for ActiveCall<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

static NEXT_MATERIALIZE_REQUEST_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ChildLane {
    Unclaimed,
    Ordinary,
    Typed,
}

pub struct MaterializeRequest<'a> {
    component_name: &'static str,
    payload: &'a ComponentPayload,
    operations: &'a [crate::view::spec::SpecOp],
    runtime: &'a Rc<crate::ShellRuntime>,
    resolve_element: &'a mut ResolveElement<'a>,
    window: Option<&'a mut Window>,
    cx: Option<&'a mut App>,
    style: Option<StyleRefinement>,
    children: Children,
    /// Children this request has not resolved yet, oldest first. A cursor
    /// rather than repeated `remove(0)`, so a component with many children
    /// costs one pass instead of one shift per child.
    child_specs: ChildSpecs,
    resolved_child_specs: usize,
    issued_children: usize,
    request_id: u64,
    element_id: gpui::ElementId,
    child_lane: ChildLane,
    slots: Slots,
    /// Deferred slots, still unbuilt. A factory leases the snapshot and
    /// allocates, so one is built only when an adapter asks for it by name.
    slot_factory_specs: SlotSpecs,
    make_slot_factory: &'a dyn Fn(u32) -> ComponentElementFactory,
    disabled: bool,
    selected: bool,
    on_click: Option<crate::view::spec::CallbackId>,
    application_owner: Option<(
        Rc<crate::runtime::ApplicationGeneration>,
        gpui::WeakEntity<crate::ScriptView>,
    )>,
}

pub(crate) type Children = SmallVec<[AnyElement; 8]>;

pub(crate) type ChildSpecs = SmallVec<[(u32, Option<&'static str>); 8]>;

pub(crate) type Slots = SmallVec<[(&'static str, AnyElement); 2]>;

pub(crate) type SlotSpecs = SmallVec<[(&'static str, u32); 2]>;

pub(crate) struct MaterializeRequestInit<'a> {
    pub component_name: &'static str,
    pub element_id: gpui::ElementId,
    pub payload: &'a ComponentPayload,
    pub operations: &'a [crate::view::spec::SpecOp],
    pub runtime: &'a Rc<crate::ShellRuntime>,
    pub resolve_element: &'a mut ResolveElement<'a>,
    pub style: StyleRefinement,
    pub children: Children,
    pub child_specs: ChildSpecs,
    pub slots: Slots,
    pub slot_factory_specs: SlotSpecs,
    pub make_slot_factory: &'a dyn Fn(u32) -> ComponentElementFactory,
    pub disabled: bool,
    pub selected: bool,
    pub on_click: Option<crate::view::spec::CallbackId>,
    pub application_owner: Option<(
        Rc<crate::runtime::ApplicationGeneration>,
        gpui::WeakEntity<crate::ScriptView>,
    )>,
}

impl<'a> MaterializeRequest<'a> {
    pub(crate) fn new(init: MaterializeRequestInit<'a>) -> Self {
        Self {
            component_name: init.component_name,
            payload: init.payload,
            operations: init.operations,
            runtime: init.runtime,
            resolve_element: init.resolve_element,
            window: None,
            cx: None,
            style: Some(init.style),
            children: init.children,
            child_specs: init.child_specs,
            resolved_child_specs: 0,
            issued_children: 0,
            request_id: NEXT_MATERIALIZE_REQUEST_ID.fetch_add(1, Ordering::Relaxed),
            element_id: init.element_id,
            child_lane: ChildLane::Unclaimed,
            slots: init.slots,
            slot_factory_specs: init.slot_factory_specs,
            make_slot_factory: init.make_slot_factory,
            disabled: init.disabled,
            selected: init.selected,
            on_click: init.on_click,
            application_owner: init.application_owner,
        }
    }

    /// Returns an application-lifecycle effect capability for this materialization.
    /// The effect is deferred beyond render and is retired with the root view.
    pub fn app_effects(&self) -> anyhow::Result<ComponentAppEffects> {
        let (application, view) = self.application_owner.clone().ok_or_else(|| {
            anyhow::anyhow!("component app effects require a root application snapshot")
        })?;
        Ok(ComponentAppEffects::new(self.runtime, application, view))
    }

    /// The element id of the spec node being materialized: the script's `key`
    /// for it, or its address in the description.
    ///
    /// A component that keeps per-element state — a hitbox, a hover, a cached
    /// path — keys it on this, so two of the same component in one description
    /// stay apart instead of sharing one slot. Plain elements already carry it;
    /// a registered component reads it from here.
    pub fn element_id(&self) -> &gpui::ElementId {
        &self.element_id
    }

    pub fn payload(&self) -> &ComponentPayload {
        self.payload
    }

    pub(crate) fn attach_render_authority(&mut self, window: &'a mut Window, cx: &'a mut App) {
        self.window = Some(window);
        self.cx = Some(cx);
    }

    /// Runs `body` with the active GPUI render authority.
    ///
    /// This capability exists for components such as overlays whose native
    /// constructors require the current [`Window`] and [`App`]. The shell
    /// enforces only the references' lifetime and availability during the
    /// render phase. These are raw GPUI authorities and can mutate application
    /// state; adapters remain responsible for following their own state and
    /// callback conventions and must not retain either reference.
    pub fn with_window_app<R>(
        &mut self,
        body: impl FnOnce(&mut Window, &mut App) -> anyhow::Result<R>,
    ) -> anyhow::Result<R> {
        let window = self
            .window
            .as_deref_mut()
            .ok_or_else(|| anyhow::anyhow!("render Window authority is unavailable"))?;
        let cx = self
            .cx
            .as_deref_mut()
            .ok_or_else(|| anyhow::anyhow!("render App authority is unavailable"))?;
        body(window, cx)
    }

    pub fn methods(&self) -> impl Iterator<Item = &RecordedComponentMethod> {
        self.operations
            .iter()
            .filter_map(|operation| match operation {
                crate::view::spec::SpecOp::RegisteredMethod(method) => Some(method),
                _ => None,
            })
    }

    pub fn disabled(&self) -> bool {
        self.disabled
    }

    pub fn selected(&self) -> bool {
        self.selected
    }

    pub fn take_style(&mut self) -> StyleRefinement {
        self.style.take().unwrap_or_default()
    }

    /// Applies this node's style and ordinary children exactly once.
    pub fn finish<E>(mut self, mut element: E) -> anyhow::Result<AnyElement>
    where
        E: Styled + ParentElement + IntoElement + 'static,
    {
        element.style().refine(&self.take_style());
        if self.child_lane != ChildLane::Typed {
            element.extend(self.take_children()?);
        }
        Ok(element.into_any_element())
    }

    fn unread_parts(&self) -> (bool, usize, Vec<&'static str>) {
        (
            self.style.is_some(),
            self.children_len(),
            self.slots
                .iter()
                .map(|(name, _)| *name)
                .chain(
                    self.slot_factory_specs
                        .iter()
                        .filter(|(name, _)| !self.slots.iter().any(|(eager, _)| eager == name))
                        .map(|(name, _)| *name),
                )
                .collect(),
        )
    }

    pub fn resolve_element(&mut self, argument: &ComponentArgument) -> anyhow::Result<AnyElement> {
        let ComponentArgument::Element(element) = argument else {
            anyhow::bail!("component argument is not an Element");
        };
        (self.resolve_element)(*element, self.window.as_deref_mut(), self.cx.as_deref_mut())
    }
}

impl Drop for MaterializeRequest<'_> {
    fn drop(&mut self) {
        let (style, children, slots) = self.unread_parts();
        if style {
            tracing::warn!(
                "{} did not consume its style; call MaterializeRequest::finish or take_style",
                self.component_name
            );
        }
        if children != 0 {
            tracing::warn!(
                "{} did not consume {} child element(s)",
                self.component_name,
                children
            );
        }
        for name in slots {
            tracing::warn!(
                "{} has no `{name}` slot, so the element given to it is not rendered at all",
                self.component_name
            );
        }
    }
}
