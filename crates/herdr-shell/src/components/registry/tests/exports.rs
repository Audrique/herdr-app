use super::*;

#[test]
fn duplicate_methods_are_rejected_with_the_component_name() {
    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    let error = registry
        .register(
            ComponentDescriptor::new("Button", Arc::new(EmptyMaterializer))
                .with_constructors(vec![nullary("Button")])
                .with_methods(vec![
                    MethodDescriptor::new("disabled", Vec::new(), |_| {
                        Ok(ComponentPayload::new(()))
                    })
                    .with_documentation("Disables the button."),
                    MethodDescriptor::new("disabled", Vec::new(), |_| {
                        Ok(ComponentPayload::new(()))
                    })
                    .with_documentation("Disables the button, again."),
                ]),
        )
        .unwrap_err();

    assert_eq!(
        error,
        RegistryError::DuplicateMethod {
            component: "Button",
            method: "disabled",
        }
    );
}

#[test]
fn duplicate_exports_inside_one_descriptor_are_rejected() {
    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    let error = registry
        .register(empty_descriptor(
            "Button",
            vec![nullary("Button"), nullary("Button")],
        ))
        .unwrap_err();

    assert_eq!(error, RegistryError::DuplicateExport("Button"));
}

#[test]
fn invalid_and_reserved_javascript_exports_are_rejected() {
    for export in ["not-valid", "class"] {
        let mut registry =
            ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE)
                .unwrap();
        let error = registry
            .register(empty_descriptor("Button", vec![nullary(export)]))
            .unwrap_err();
        assert_eq!(error, RegistryError::InvalidExport(export));
    }
}

#[test]
fn deprecated_exports_must_name_another_export_from_the_same_descriptor() {
    for replacement in ["MissingButton", "OldButton"] {
        let mut registry =
            ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE)
                .unwrap();
        let error = registry
            .register(empty_descriptor(
                "Button",
                vec![
                    nullary("Button"),
                    nullary("OldButton").with_deprecation(replacement, "Use Button."),
                ],
            ))
            .unwrap_err();
        assert_eq!(
            error,
            RegistryError::InvalidDeprecationReplacement {
                component: "Button",
                export: "OldButton",
                replacement,
            }
        );
    }
}

#[test]
fn rejected_registration_leaves_the_name_exports_and_id_available() {
    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    let invalid = empty_descriptor("Menu", vec![nullary("OpenMenu"), nullary("class")]);
    assert!(matches!(
        registry.register(invalid),
        Err(RegistryError::InvalidExport("class"))
    ));
    let valid = empty_descriptor("Menu", vec![nullary("OpenMenu")]);
    let id = registry.register(valid).unwrap();
    assert_eq!(id.as_u32(), 0);
    assert_eq!(registry.freeze().descriptor(id).unwrap().name(), "Menu");
}
