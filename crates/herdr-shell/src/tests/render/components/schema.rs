use crate::ShellRuntime;
use crate::tests::window::blank_window;
use gpui::TestAppContext;

#[gpui::test]
fn descriptor_drives_runtime_and_typescript(cx: &mut TestAppContext) {
    use std::sync::{Arc, Mutex};

    use gpui::{AnyElement, IntoElement as _, div};

    use crate::{
        ArgumentDescriptor, ArgumentSchema, COMPONENT_REGISTRY_API_VERSION, ComponentArgument,
        ComponentDescriptor, ComponentMaterializer, ComponentPayload, ComponentRegistry,
        ConstructorDescriptor, MaterializeRequest, MethodDescriptor,
    };

    struct TestBoxMaterializer(Arc<Mutex<Vec<String>>>);

    impl ComponentMaterializer for TestBoxMaterializer {
        fn materialize(&self, request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
            let id = request.payload().downcast_ref::<String>().unwrap().clone();
            let tone = request
                .methods()
                .find(|method| method.name() == "tone")
                .unwrap()
                .payload()
                .downcast_ref::<String>()
                .unwrap()
                .clone();
            self.0.lock().unwrap().extend([id, tone]);
            Ok(div().into_any_element())
        }
    }

    cx.update(crate::init);
    let materialized = Arc::new(Mutex::new(Vec::new()));
    let mut registry = ComponentRegistry::new(
        COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    registry
        .register(
            ComponentDescriptor::new(
                "TestBox",
                Arc::new(TestBoxMaterializer(materialized.clone())),
            )
            .with_constructors(vec![ConstructorDescriptor::new(
                "TestBox",
                vec![ArgumentDescriptor::new("id", ArgumentSchema::String)],
                |arguments| match arguments {
                    [ComponentArgument::String(id)] => Ok(ComponentPayload::new(id.clone())),
                    _ => Err("TestBox.new(id) expects a string".into()),
                },
            )])
            .with_methods(vec![
                MethodDescriptor::new(
                    "tone",
                    vec![ArgumentDescriptor::new("value", ArgumentSchema::String)],
                    |arguments| match arguments {
                        [ComponentArgument::String(value)] => {
                            Ok(ComponentPayload::new(value.clone()))
                        }
                        _ => Err("tone(value) expects a string".into()),
                    },
                )
                .with_documentation("A test-only method.")
                .with_documentation("Sets the visual tone."),
            ])
            .with_documentation("A test component."),
        )
        .unwrap();
    let components = registry.freeze().unwrap();
    let declarations = crate::typings::type_declarations(&components);
    assert!(declarations.contains("declare module \"gpui-component\""));
    // `disabled`, `selected` and `on_click` join the omission because this
    // descriptor declares none of them, and the runtime refuses them for a
    // registered component that does not.
    assert!(declarations.contains(
        "export type TestBoxElement = Omit<NativeElement, \"tone\" | \"disabled\" | \"selected\" | \"on_click\" | \"role\" | \"transition\"> & {"
    ));
    assert!(
        declarations
            .contains("import { ClickEvent, Context, Element, NativeElement } from \"gpui-kit\";")
    );
    assert!(declarations.contains("export const TestBox: { new(id: string): TestBoxElement }"));
    assert!(declarations.contains("tone(value: string): TestBoxElement;"));
    assert!(declarations.contains("A test component."));
    assert!(declarations.contains("Sets the visual tone."));

    let runtime = ShellRuntime::new_isolated_with_components(components).unwrap();
    let view_type = runtime
        .load_source(
            "registered.js",
            r#"
import { View } from "gpui-kit";
import { TestBox } from "gpui-component";
export default class Registered extends View {
  render() { return new TestBox("alpha").tone("quiet"); }
}
"#,
        )
        .unwrap();
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .unwrap();
    let snapshot = context
        .update(|window, cx| {
            runtime.build_snapshot(&object, None, crate::host::policy::default(), window, cx)
        })
        .unwrap();
    let tree = snapshot.debug_tree();
    context.update(|window, cx| {
        drop(crate::materialize::materialize(
            &runtime, &snapshot, window, cx,
        ));
    });

    assert!(tree.starts_with("TestBox"), "unexpected tree: {tree}");
    assert!(tree.contains(":tone(registered)"), "missing method: {tree}");
    assert_eq!(*materialized.lock().unwrap(), ["alpha", "quiet"]);
}

#[gpui::test]
fn registered_method_schema_overrides_legacy_dispatch(cx: &mut TestAppContext) {
    use crate::{
        ArgumentDescriptor, ArgumentSchema, COMPONENT_REGISTRY_API_VERSION, ComponentDescriptor,
        ComponentPayload, ComponentRegistry, ConstructorDescriptor, MethodDescriptor,
    };
    use std::sync::Arc;

    cx.update(crate::init);
    let mut registry = ComponentRegistry::new(
        COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    registry
        .register(
            ComponentDescriptor::new("StrictBox", Arc::new(super::BlankComponent))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "StrictBox",
                    Vec::new(),
                    |_| Ok(ComponentPayload::new(())),
                )])
                .with_methods(vec![
                    MethodDescriptor::new(
                        "disabled",
                        vec![ArgumentDescriptor::new("value", ArgumentSchema::Boolean)],
                        |_| Ok(ComponentPayload::new(())),
                    )
                    .with_documentation("A test-only method."),
                ]),
        )
        .unwrap();
    let runtime = ShellRuntime::new_isolated_with_components(registry.freeze().unwrap()).unwrap();
    let view_type = runtime
        .load_source(
            "strict.js",
            r#"
import { View } from "gpui-kit";
import { StrictBox } from "gpui-component";
export default class Strict extends View { render() { return new StrictBox().disabled("yes"); } }
"#,
        )
        .unwrap();
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .unwrap();
    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("disabled(value) expects a boolean"),
        "{error:#}"
    );
}

#[gpui::test]
fn registered_argument_conversion_has_recursive_depth_and_aggregate_budgets(
    cx: &mut TestAppContext,
) {
    use crate::{
        ArgumentDescriptor, ArgumentSchema, COMPONENT_REGISTRY_API_VERSION, ComponentDescriptor,
        ComponentPayload, ComponentRegistry, ConstructorDescriptor,
    };
    use std::sync::Arc;

    cx.update(crate::init);
    let mut registry = ComponentRegistry::new(
        COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    registry
        .register(
            ComponentDescriptor::new("BudgetBox", Arc::new(super::BlankComponent))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "BudgetBox",
                    vec![ArgumentDescriptor::new("value", ArgumentSchema::String)],
                    |_| Ok(ComponentPayload::new(())),
                )])
                .with_methods(Vec::new()),
        )
        .unwrap();
    let runtime = ShellRuntime::new_isolated_with_components(registry.freeze().unwrap()).unwrap();
    let mut context = blank_window(cx);

    for (name, body, expected) in [
        (
            "deep.js",
            "let value = 'x'; for (let i = 0; i < 40; i++) value = [value]; return new BudgetBox(value);",
            "nested too deeply",
        ),
        (
            "wide.js",
            "let value = []; for (let i = 0; i < 101; i++) { let row = []; for (let j = 0; j < 100; j++) row.push('x'); value.push(row); } return new BudgetBox(value);",
            "too many nested values",
        ),
    ] {
        let source = format!(
            "import {{ View }} from 'gpui-kit'; import {{ BudgetBox }} from 'gpui-component'; export default class Budgeted extends View {{ render() {{ {body} }} }}"
        );
        let view_type = runtime.load_source(name, &source).unwrap();
        let object = context
            .update(|window, cx| runtime.instantiate(&view_type, window, cx))
            .unwrap();
        let error = context
            .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
            .unwrap_err();
        assert!(error.to_string().contains(expected), "{error:#}");
    }
}

#[gpui::test]
fn failed_registered_factory_does_not_claim_elements_or_persist_callbacks(cx: &mut TestAppContext) {
    use crate::{
        ArgumentDescriptor, ArgumentSchema, COMPONENT_REGISTRY_API_VERSION, ComponentDescriptor,
        ComponentPayload, ComponentRegistry, ConstructorDescriptor, MethodDescriptor,
    };
    use std::sync::Arc;

    cx.update(crate::init);
    let mut registry = ComponentRegistry::new(
        COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    registry
        .register(
            ComponentDescriptor::new("RejectBox", Arc::new(super::BlankComponent))
                .with_constructors(vec![
                    ConstructorDescriptor::new(
                        "RejectBox",
                        vec![
                            ArgumentDescriptor::new("child", ArgumentSchema::Element),
                            ArgumentDescriptor::new(
                                "handler",
                                ArgumentSchema::Callback("() => void"),
                            ),
                        ],
                        |_| Err("RejectBox deliberately rejects its payload".into()),
                    ),
                    ConstructorDescriptor::new("MethodBox", Vec::new(), |_| {
                        Ok(ComponentPayload::new(()))
                    }),
                    ConstructorDescriptor::new(
                        "ValidateBox",
                        vec![
                            ArgumentDescriptor::new(
                                "handler",
                                ArgumentSchema::Callback("() => void"),
                            ),
                            ArgumentDescriptor::new("enabled", ArgumentSchema::Boolean),
                        ],
                        |_| Ok(ComponentPayload::new(())),
                    ),
                ])
                .with_methods(vec![
                    MethodDescriptor::new(
                        "reject",
                        vec![
                            ArgumentDescriptor::new("child", ArgumentSchema::Element),
                            ArgumentDescriptor::new(
                                "handler",
                                ArgumentSchema::Callback("() => void"),
                            ),
                        ],
                        |_| Err("reject deliberately rejects its payload".into()),
                    )
                    .with_documentation("A test-only method."),
                ]),
        )
        .unwrap();
    let runtime = ShellRuntime::new_isolated_with_components(registry.freeze().unwrap()).unwrap();
    let view_type = runtime
        .load_source(
            "transactional-component.js",
            r#"
import { View, div } from "gpui-kit";
import { MethodBox, RejectBox, ValidateBox } from "gpui-component";
export default class Transactional extends View {
  render() {
    const child = div();
    try { new RejectBox(child, () => {}); } catch (_) {}
    const methodChild = div();
    try { new MethodBox().reject(methodChild, () => {}); } catch (_) {}
    try { new ValidateBox(() => {}, "not boolean"); } catch (_) {}
    return div().child(child).child(methodChild);
  }
}
"#,
        )
        .unwrap();
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .unwrap();
    let snapshot = context
        .update(|window, cx| {
            runtime.build_snapshot(&object, None, crate::host::policy::default(), window, cx)
        })
        .unwrap();

    assert_eq!(snapshot.debug_tree(), "div\n  div\n  div\n");
    assert_eq!(runtime.live_callbacks(), 0);
}

#[gpui::test]
fn registered_entity_arguments_validate_the_actual_entity_kind(cx: &mut TestAppContext) {
    use crate::{
        ArgumentDescriptor, ArgumentSchema, COMPONENT_REGISTRY_API_VERSION, ComponentDescriptor,
        ComponentPayload, ComponentRegistry, ConstructorDescriptor, MethodDescriptor,
    };
    use std::sync::Arc;

    cx.update(crate::init);
    let mut registry = ComponentRegistry::new(
        COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    registry
        .register(
            ComponentDescriptor::new("FocusBox", Arc::new(super::BlankComponent))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "FocusBox",
                    vec![ArgumentDescriptor::new(
                        "focus",
                        ArgumentSchema::Entity("FocusHandle"),
                    )],
                    |_| Ok(ComponentPayload::new(())),
                )])
                .with_methods(vec![
                    MethodDescriptor::new(
                        "disabled",
                        vec![ArgumentDescriptor::new("disabled", ArgumentSchema::Boolean)],
                        |_| Ok(ComponentPayload::new(())),
                    )
                    .with_documentation("A test-only method."),
                    MethodDescriptor::new(
                        "selected",
                        vec![ArgumentDescriptor::new("selected", ArgumentSchema::Boolean)],
                        |_| Ok(ComponentPayload::new(())),
                    )
                    .with_documentation("A test-only method."),
                    MethodDescriptor::new(
                        "on_click",
                        vec![ArgumentDescriptor::new(
                            "handler",
                            ArgumentSchema::Callback("(event, cx) => void"),
                        )],
                        |_| Ok(ComponentPayload::new(())),
                    )
                    .with_documentation("A test-only method."),
                ]),
        )
        .unwrap();
    let runtime = ShellRuntime::new_isolated_with_components(registry.freeze().unwrap()).unwrap();
    let view_type = runtime
        .load_source(
            "wrong-entity-kind.js",
            r#"
import { View } from "gpui-kit";
import { InputState } from "gpui-base";
import { FocusBox } from "gpui-component";
export default class WrongKind extends View {
  init() { this.input = InputState.new(); }
  render() { return new FocusBox(this.input); }
}
"#,
        )
        .unwrap();
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .unwrap();
    let error = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .unwrap_err();

    assert!(
        error
            .to_string()
            .contains("FocusBox(focus) expects a FocusHandle entity"),
        "{error:#}"
    );
}
