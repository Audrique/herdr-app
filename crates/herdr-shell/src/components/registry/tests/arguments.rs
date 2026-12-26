use super::*;

#[test]
fn method_and_argument_names_must_be_javascript_identifiers() {
    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    let error = registry
        .register(empty_descriptor("not-valid", vec![nullary("Button")]))
        .unwrap_err();
    assert_eq!(error, RegistryError::InvalidComponent("not-valid"));

    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    let error = registry
        .register(
            ComponentDescriptor::new("Button", Arc::new(EmptyMaterializer))
                .with_constructors(vec![nullary("Button")])
                .with_methods(vec![MethodDescriptor::new("not-valid", Vec::new(), |_| {
                    Ok(ComponentPayload::new(()))
                })]),
        )
        .unwrap_err();
    assert_eq!(
        error,
        RegistryError::InvalidMethod {
            component: "Button",
            method: "not-valid",
        }
    );

    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    let error = registry
        .register(empty_descriptor(
            "Button",
            vec![ConstructorDescriptor::new(
                "Button",
                vec![ArgumentDescriptor::new("class", ArgumentSchema::String)],
                |_| Ok(ComponentPayload::new(())),
            )],
        ))
        .unwrap_err();
    assert_eq!(
        error,
        RegistryError::InvalidArgument {
            component: "Button",
            callable: "Button",
            argument: "class",
        }
    );
}

#[test]
fn required_arguments_cannot_follow_optional_arguments() {
    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    let error = registry
        .register(empty_descriptor(
            "Button",
            vec![ConstructorDescriptor::new(
                "Button",
                vec![
                    ArgumentDescriptor::new(
                        "label",
                        ArgumentSchema::Optional(Box::new(ArgumentSchema::String)),
                    ),
                    ArgumentDescriptor::new("id", ArgumentSchema::String),
                ],
                |_| Ok(ComponentPayload::new(())),
            )],
        ))
        .unwrap_err();
    assert_eq!(
        error,
        RegistryError::RequiredArgumentAfterOptional {
            component: "Button",
            callable: "Button",
            argument: "id",
        }
    );
}

#[test]
fn argument_schemas_are_validated_recursively() {
    for (schema, reason) in [
        (
            ArgumentSchema::Array(Box::new(ArgumentSchema::Enum(&[]))),
            "enum must contain at least one literal",
        ),
        (
            ArgumentSchema::Optional(Box::new(ArgumentSchema::Array(Box::new(
                ArgumentSchema::Enum(&["quiet", "quiet"]),
            )))),
            "enum literals must be unique",
        ),
        (
            ArgumentSchema::Array(Box::new(ArgumentSchema::Enum(&[""]))),
            "enum literals must not be empty",
        ),
        (
            ArgumentSchema::Array(Box::new(ArgumentSchema::Optional(Box::new(
                ArgumentSchema::String,
            )))),
            "optional schemas are only valid for top-level arguments",
        ),
        (ArgumentSchema::Entity(""), "entity kind must not be empty"),
        (
            ArgumentSchema::Callback(" "),
            "callback signature must not be empty",
        ),
    ] {
        let mut registry =
            ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE)
                .unwrap();
        let error = registry
            .register(empty_descriptor(
                "Button",
                vec![ConstructorDescriptor::new(
                    "Button",
                    vec![ArgumentDescriptor::new("value", schema)],
                    |_| Ok(ComponentPayload::new(())),
                )],
            ))
            .unwrap_err();
        assert_eq!(
            error,
            RegistryError::InvalidArgumentSchema {
                component: "Button",
                callable: "Button",
                argument: "value",
                reason,
            }
        );
    }
}

#[test]
fn one_signature_cannot_repeat_an_argument_name() {
    let mut registry =
        ComponentRegistry::new(COMPONENT_REGISTRY_API_VERSION, DEFAULT_COMPONENT_MODULE).unwrap();
    let error = registry
        .register(empty_descriptor(
            "Button",
            vec![ConstructorDescriptor::new(
                "Button",
                vec![
                    ArgumentDescriptor::new("value", ArgumentSchema::String),
                    ArgumentDescriptor::new("value", ArgumentSchema::Boolean),
                ],
                |_| Ok(ComponentPayload::new(())),
            )],
        ))
        .unwrap_err();
    assert_eq!(
        error,
        RegistryError::DuplicateArgument {
            component: "Button",
            callable: "Button",
            argument: "value",
        }
    );
}
