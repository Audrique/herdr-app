mod arguments;
mod exports;
mod state;

use super::*;
use gpui::{AnyElement, IntoElement, div};
use std::sync::Arc;

#[test]
fn component_payloads_cross_the_adapter_boundary_as_send_sync_values() {
    fn assert_send_sync<T: Send + Sync>() {}

    assert_send_sync::<ComponentPayload>();
}

struct EmptyMaterializer;

impl ComponentMaterializer for EmptyMaterializer {
    fn materialize(&self, _request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
        Ok(div().into_any_element())
    }
}

fn empty_descriptor(
    name: &'static str,
    constructors: Vec<ConstructorDescriptor>,
) -> ComponentDescriptor {
    ComponentDescriptor::new(name, Arc::new(EmptyMaterializer))
        .with_constructors(constructors)
        .with_methods(Vec::new())
}

fn nullary(export: &'static str) -> ConstructorDescriptor {
    ConstructorDescriptor::new(export, Vec::new(), |_| Ok(ComponentPayload::new(())))
}
