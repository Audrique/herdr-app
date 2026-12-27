use crate::materialize::build;

use crate::materialize::{MaterializeParts, RenderNode, element_id, materialize_factory_subtree};
use crate::view::snapshot::RenderSnapshot;
use crate::view::spec::{Component, SpecId, SpecNode};
use gpui::{AnyElement, App, IntoElement, ParentElement, Window, div};
use smallvec::SmallVec;
use std::rc::Rc;

#[inline(never)]
pub(super) fn build(
    source: RenderNode<'_>,
    component: crate::view::spec::RegisteredComponentSpec,
    parts: Box<MaterializeParts>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let RenderNode {
        runtime,
        snapshot,
        arena,
        node,
        id,
        inherited,
    } = source;
    let MaterializeParts {
        refinement,
        behavior,
        children,
        slots,
        slot_specs,
        ..
    } = *parts;
    let identity = element_id(id, behavior.key.clone());
    let Some(descriptor) = runtime.component_registry().descriptor(component.id()) else {
        tracing::error!(
            "registered component `{}` has an unknown registry id {}",
            component.name(),
            component.id().as_u32()
        );
        return div()
            .child(format!("Unknown component: {}", component.name()))
            .into_any_element();
    };
    let mut resolve_element = |element, window: Option<&mut Window>, cx: Option<&mut App>| {
        let window =
            window.ok_or_else(|| anyhow::anyhow!("render Window authority is unavailable"))?;
        let cx = cx.ok_or_else(|| anyhow::anyhow!("render App authority is unavailable"))?;
        Ok(source.element(element, window, cx))
    };
    let child_specs = node
        .children()
        .iter()
        .map(|child| {
            let name = arena
                .node(*child)
                .and_then(SpecNode::component)
                .and_then(|component| match component {
                    Component::Registered(component) => Some(component.name()),
                    _ => None,
                });
            (*child, name)
        })
        .collect();
    // A factory leases the snapshot and allocates an `Rc` per slot, and most
    // adapters read their slots eagerly. So the request is handed the recipe
    // rather than the product, and builds one only for a slot actually asked
    // for by name.
    let slot_factory_specs: crate::components::registry::SlotSpecs = match snapshot {
        Some(_) => slot_specs.iter().copied().collect(),
        None => SmallVec::new(),
    };
    let make_slot_factory = |slot: SpecId| {
        let snapshot = snapshot.cloned();
        let runtime = Rc::downgrade(runtime);
        crate::ComponentElementFactory::new(move |window, cx| {
            let runtime = runtime.upgrade().ok_or_else(|| {
                anyhow::anyhow!("component element factory runtime has been released")
            })?;
            let snapshot = snapshot
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("component element factory has no snapshot"))?;
            anyhow::ensure!(
                snapshot.belongs_to(&runtime),
                "component element factory belongs to a different runtime"
            );
            materialize_factory_subtree(&runtime, snapshot, slot, inherited, window, cx)
        })
    };
    let mut request =
        crate::MaterializeRequest::new(crate::components::registry::MaterializeRequestInit {
            component_name: component.name(),
            element_id: identity,
            payload: component.payload(),
            operations: node.ops(),
            runtime,
            resolve_element: &mut resolve_element,
            style: refinement,
            children,
            child_specs,
            slots,
            slot_factory_specs,
            make_slot_factory: &make_slot_factory,
            disabled: behavior.disabled,
            selected: behavior.selected,
            on_click: behavior.on_click,
            application_owner: snapshot.and_then(RenderSnapshot::application_owner),
        });
    request.attach_render_authority(window, cx);
    match descriptor.materializer().materialize(request) {
        Ok(element) => element,
        Err(error) => {
            build::failed(component.name(), error);
            div()
                .child(format!("Failed to render {}", component.name()))
                .into_any_element()
        }
    }
}
