use super::base_declarations;
use crate::typings::type_declarations;

#[test]
fn registered_state_factories_are_declared_from_the_runtime_catalog() {
    let mut registry = crate::ComponentRegistry::new(
        crate::COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    registry
        .register_state(
            crate::StateDescriptor::new(
                "InputState",
                "InputState",
                vec![crate::ArgumentDescriptor::new(
                    "text",
                    crate::ArgumentSchema::String,
                )],
                |_, _, _| Ok(Box::new(())),
            )
            .with_documentation("Retained input state."),
        )
        .unwrap();

    let declarations = type_declarations(&registry.freeze().unwrap());

    assert!(declarations.contains("export interface InputState"));
    assert!(declarations.contains("export function InputState(text: string): InputState;"));
    assert!(declarations.contains("Retained input state."));
}

/// Every method name declared in the `Element` interface, in order.
/// A registered component answers `disabled`, `selected` and `on_click`
/// only when its descriptor declares them. The declarations have to say so,
/// or an editor green-lights a call that always throws — which is how
/// `Button.disabled(true)` reached a running application.
#[gpui::test]
fn withheld_common_behaviors_are_declared_uncallable_rather_than_removed() {
    use crate::{
        ComponentDescriptor, ComponentMaterializer, ComponentPayload, ComponentRegistry,
        ConstructorDescriptor, MaterializeRequest,
    };
    use std::sync::Arc;

    struct Empty;
    impl ComponentMaterializer for Empty {
        fn materialize(&self, request: MaterializeRequest<'_>) -> anyhow::Result<gpui::AnyElement> {
            request.finish(gpui::div())
        }
    }

    let mut registry = crate::ComponentRegistry::new(
        crate::COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    registry
        .register(
            ComponentDescriptor::new("Plain", Arc::new(Empty))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "Plain",
                    Vec::new(),
                    |_| Ok(ComponentPayload::new(())),
                )])
                .with_documentation("A component declaring no common behavior."),
        )
        .unwrap();
    let _ = &registry as &ComponentRegistry;
    let declarations = type_declarations(&registry.freeze().unwrap());

    for behavior in crate::components::registry::REGISTERED_COMMON_BEHAVIORS
        .into_iter()
        .chain(["role", "transition"])
    {
        assert!(
            declarations.contains(&format!("{behavior}(unavailable: never): never;")),
            "`{behavior}` must be declared uncallable on a component that does not declare it"
        );
    }
    // The common native surface is retained, with unsupported behaviors
    // explicitly redeclared as uncallable.
    assert!(
        declarations.contains(
            "export type PlainElement = Omit<NativeElement, \"disabled\" | \"selected\" | \"on_click\" | \"role\" | \"transition\">"
        ),
        "{declarations}"
    );
}

#[test]
fn component_constructor_shapes_name_only_reusable_public_concepts() {
    let declarations = base_declarations();
    let base = declarations
        .split_once("declare module \"gpui-base\" {")
        .expect("gpui-base declarations")
        .1
        .split_once("\n}\n")
        .expect("end of gpui-base declarations")
        .0;
    assert!(base.contains("export interface ComponentType"));
    assert!(base.contains("export interface PartType"));
    assert!(!declarations.contains("IndexedComponentType"));
    assert!(declarations.contains(
        "export const TableRow: { new: (id: string | number, row_index: number) => NativeElement };"
    ));
    assert!(declarations.contains(
        "export const TableCell: { new: (id: string | number, column_index: number) => NativeElement };"
    ));
}
