mod children;
mod slots;

use super::*;
use gpui::div;

#[test]
fn denied_reentry_does_not_release_the_outer_call() {
    let active = Cell::new(false);
    let outer = ActiveCall::enter(&active, "busy").unwrap();
    assert!(ActiveCall::enter(&active, "busy").is_err());
    assert!(active.get());
    drop(outer);
    assert!(ActiveCall::enter(&active, "busy").is_ok());
}

fn test_slot_factory(_: u32) -> ComponentElementFactory {
    ComponentElementFactory::new(|_, _| Ok(div().into_any_element()))
}

fn inputs<'a>(
    runtime: &'a Rc<crate::ShellRuntime>,
    payload: &'a ComponentPayload,
    resolve_element: &'a mut ResolveElement<'a>,
) -> MaterializeRequestInit<'a> {
    MaterializeRequestInit {
        element_id: gpui::ElementId::Name("test".into()),
        component_name: "Test",
        payload,
        operations: &[],
        runtime,
        resolve_element,
        style: StyleRefinement::default(),
        children: SmallVec::new(),
        child_specs: SmallVec::new(),
        slots: SmallVec::new(),
        slot_factory_specs: SmallVec::new(),
        make_slot_factory: &test_slot_factory,
        disabled: false,
        selected: false,
        on_click: None,
        application_owner: None,
    }
}
