use crate::ShellRuntime;
use crate::tests::window::blank_window;
use gpui::TestAppContext;

#[gpui::test]
fn materialize_request_resolves_opaque_component_arguments(cx: &mut TestAppContext) {
    use crate::{
        ArgumentDescriptor, ArgumentSchema, COMPONENT_REGISTRY_API_VERSION, ComponentArgument,
        ComponentCallback, ComponentDescriptor, ComponentMaterializer, ComponentPayload,
        ComponentRegistry, ConstructorDescriptor, MaterializeRequest,
    };
    use gpui::{AnyElement, IntoElement as _, ParentElement as _, div};
    use std::{cell::RefCell, sync::Arc};

    thread_local! {
        static CALLBACK: RefCell<Option<ComponentCallback>> = const { RefCell::new(None) };
    }

    struct ResolvingMaterializer;
    impl ComponentMaterializer for ResolvingMaterializer {
        fn materialize(&self, mut request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
            let arguments = request
                .payload()
                .downcast_ref::<Vec<ComponentArgument>>()
                .unwrap()
                .clone();
            let child = request.resolve_element(&arguments[0])?;
            let entity = request.resolve_entity(&arguments[1])?;
            anyhow::ensure!(entity.kind() == "FocusHandle");
            let callback = request.resolve_callback(&arguments[2])?;
            CALLBACK.with(|stored| *stored.borrow_mut() = Some(callback));
            Ok(div().child(child).into_any_element())
        }
    }

    cx.update(crate::init);
    let mut registry = ComponentRegistry::new(
        COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    registry
        .register(
            ComponentDescriptor::new("ResolvedBox", Arc::new(ResolvingMaterializer))
                .with_constructors(vec![ConstructorDescriptor::new(
                    "ResolvedBox",
                    vec![
                        ArgumentDescriptor::new("child", ArgumentSchema::Element),
                        ArgumentDescriptor::new("focus", ArgumentSchema::Entity("FocusHandle")),
                        ArgumentDescriptor::new("handler", ArgumentSchema::Callback("() => void")),
                    ],
                    |arguments| Ok(ComponentPayload::new(arguments.to_vec())),
                )])
                .with_methods(Vec::new()),
        )
        .unwrap();
    let runtime = ShellRuntime::new_isolated_with_components(registry.freeze().unwrap()).unwrap();
    let view_type = runtime
        .load_source(
            "resolved-component.js",
            r#"
import { View, div } from "gpui-kit";
import { ResolvedBox } from "gpui-component";
export default class Resolved extends View {
  init(_props, cx) { this.focus = cx.focus_handle(); }
  render() {
    return new ResolvedBox(div(), this.focus, (text, number, flag, cx) => {
      throw new Error(`adapter callback ran: ${text}|${number}|${flag}|${typeof cx.notify}`);
    });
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
    context.update(|window, cx| {
        drop(crate::materialize::materialize(
            &runtime, &snapshot, window, cx,
        ));
    });
    let callback = CALLBACK.with(|stored| stored.borrow_mut().take().unwrap());
    let error = context
        .update(|window, cx| {
            callback.invoke_with(
                &[
                    crate::ComponentCallbackArgument::String("alpha".into()),
                    crate::ComponentCallbackArgument::Number(2.5),
                    crate::ComponentCallbackArgument::Boolean(true),
                ],
                window,
                cx,
            )
        })
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("adapter callback ran: alpha|2.5|true|function"),
        "{error:#}"
    );
}

#[gpui::test]
fn registered_parent_can_inspect_and_materialize_a_registered_typed_child(cx: &mut TestAppContext) {
    use crate::{
        COMPONENT_REGISTRY_API_VERSION, ComponentDescriptor, ComponentMaterializer,
        ComponentPayload, ComponentRegistry, ConstructorDescriptor, MaterializeRequest,
    };
    use gpui::{AnyElement, ParentElement as _, div};
    use std::{cell::RefCell, sync::Arc};

    thread_local! {
        static CHILD_NAME: RefCell<Option<&'static str>> = const { RefCell::new(None) };
    }

    struct LeafMaterializer;
    impl ComponentMaterializer for LeafMaterializer {
        fn materialize(&self, request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
            request.finish(div().child("leaf"))
        }
    }

    struct ParentMaterializer;
    impl ComponentMaterializer for ParentMaterializer {
        fn materialize(&self, mut request: MaterializeRequest<'_>) -> anyhow::Result<AnyElement> {
            let mut children = request.take_typed_children().unwrap();
            anyhow::ensure!(children.len() == 1);
            let mut child = children.pop().unwrap();
            CHILD_NAME.with(|name| *name.borrow_mut() = child.component_name());
            let child = request.materialize_child(&mut child)?;
            request.finish(div().child(child))
        }
    }

    fn descriptor(
        name: &'static str,
        materializer: Arc<dyn ComponentMaterializer>,
    ) -> ComponentDescriptor {
        ComponentDescriptor::new(name, materializer)
            .with_constructors(vec![ConstructorDescriptor::new(name, Vec::new(), |_| {
                Ok(ComponentPayload::new(()))
            })])
            .with_methods(Vec::new())
    }

    cx.update(crate::init);
    let mut registry = ComponentRegistry::new(
        COMPONENT_REGISTRY_API_VERSION,
        crate::DEFAULT_COMPONENT_MODULE,
    )
    .unwrap();
    registry
        .register(descriptor("TypedLeaf", Arc::new(LeafMaterializer)))
        .unwrap();
    registry
        .register(descriptor("TypedParent", Arc::new(ParentMaterializer)))
        .unwrap();
    let runtime = ShellRuntime::new_isolated_with_components(registry.freeze().unwrap()).unwrap();
    let view_type = runtime
        .load_source(
            "typed-child.js",
            r#"
import { View } from "gpui-kit";
import { TypedLeaf, TypedParent } from "gpui-component";
export default class TypedChildView extends View {
  render() { return new TypedParent().child(new TypedLeaf()); }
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
    context.update(|window, cx| {
        drop(crate::materialize::materialize(
            &runtime, &snapshot, window, cx,
        ));
    });

    assert_eq!(CHILD_NAME.with(|name| *name.borrow()), Some("TypedLeaf"));
}
