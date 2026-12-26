use super::*;

fn state(export: &'static str, kind: &'static str) -> StateDescriptor {
    StateDescriptor::new(export, kind, Vec::new(), |_, _, _| Ok(Box::new(0usize)))
}

#[test]
fn state_exports_share_the_component_export_namespace() {
    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    registry
        .register_state(state("InputState", "InputState"))
        .unwrap();

    assert_eq!(
        registry
            .register(empty_descriptor("Input", vec![nullary("InputState")]))
            .unwrap_err(),
        RegistryError::DuplicateExport("InputState")
    );
}

#[test]
fn state_descriptors_validate_export_kind_and_arguments() {
    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    assert_eq!(
        registry
            .register_state(state("class", "State"))
            .unwrap_err(),
        RegistryError::InvalidExport("class")
    );
    assert_eq!(
        registry
            .register_state(state("State", "bad-kind"))
            .unwrap_err(),
        RegistryError::InvalidStateKind("bad-kind")
    );
    assert_eq!(
        registry
            .register_state(StateDescriptor::new(
                "State",
                "State",
                vec![ArgumentDescriptor::new("class", ArgumentSchema::String)],
                |_, _, _| Ok(Box::new(())),
            ))
            .unwrap_err(),
        RegistryError::InvalidArgument {
            component: "State",
            callable: "State",
            argument: "class",
        }
    );

    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    registry
        .register_state(state("FirstState", "SharedState"))
        .unwrap();
    assert_eq!(
        registry
            .register_state(state("SecondState", "SharedState"))
            .unwrap_err(),
        RegistryError::DuplicateStateKind("SharedState")
    );
}

#[test]
fn frozen_registry_module_declares_state_exports() {
    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    registry
        .register_state(state("InputState", "InputState"))
        .unwrap();

    let source = registry.freeze().javascript_module_source("test-proof");

    assert!(source.contains("export { InputState }"), "{source}");
}

#[test]
fn retained_state_store_enforces_its_limit_without_overwriting_live_state() {
    let mut store = RetainedStateStore::default();
    for value in 0..MAX_RETAINED_COMPONENT_STATES {
        store.insert("State", None, Box::new(value)).unwrap();
    }
    let error = store.insert("State", None, Box::new(())).unwrap_err();
    assert!(error.contains("limit"), "{error}");
    assert_eq!(store.kind(0), Some("State"));
}

#[test]
fn releasing_an_application_recovers_retained_state_capacity() {
    let owner = crate::runtime::ApplicationGeneration::new(91);
    let mut store = RetainedStateStore::default();
    for value in 0..MAX_RETAINED_COMPONENT_STATES {
        store
            .insert("State", Some(owner.clone()), Box::new(value))
            .unwrap();
    }
    store.release_application(&owner);
    assert_eq!(store.len(), 0);
    store.insert("State", None, Box::new(())).unwrap();
}
