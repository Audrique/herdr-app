use crate::ShellRuntime;
use crate::tests::window::blank_window;
use gpui::TestAppContext;

#[gpui::test]
fn deprecated_alias_constructs_the_same_component_and_warns_once(cx: &mut TestAppContext) {
    use crate::{
        COMPONENT_REGISTRY_API_VERSION, ComponentDescriptor, ComponentPayload, ComponentRegistry,
        ConstructorDescriptor,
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
            ComponentDescriptor::new("TestBox", Arc::new(super::BlankComponent))
                .with_constructors(vec![
                    ConstructorDescriptor::new("TestBox", Vec::new(), |_| {
                        Ok(ComponentPayload::new(()))
                    }),
                    ConstructorDescriptor::new("OldTestBox", Vec::new(), |_| {
                        Ok(ComponentPayload::new(()))
                    })
                    .with_deprecation("TestBox", "Use TestBox instead."),
                ])
                .with_methods(Vec::new())
                .with_documentation("A test box."),
        )
        .unwrap();
    let components = registry.freeze().unwrap();
    let declarations = crate::typings::type_declarations(&components);
    assert!(declarations.contains("@deprecated Use TestBox instead."));
    let runtime = ShellRuntime::new_isolated_with_components(components).unwrap();
    let view_type = runtime
        .load_source(
            "alias.js",
            r#"
import { View } from "gpui-kit";
import { OldTestBox } from "gpui-component";
export default class Alias extends View { render() { return new OldTestBox(); } }
"#,
        )
        .unwrap();
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .unwrap();
    for _ in 0..2 {
        let tree = context
            .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
            .unwrap();
        assert_eq!(tree, "TestBox\n");
    }
    assert_eq!(runtime.deprecation_warning_count("OldTestBox"), 1);
}

#[test]
fn isolated_runtimes_write_their_own_component_declarations() {
    use crate::{
        COMPONENT_REGISTRY_API_VERSION, ComponentDescriptor, ComponentPayload, ComponentRegistry,
        ConstructorDescriptor,
    };
    use std::sync::Arc;

    let runtime = |export: &'static str| {
        let mut registry = ComponentRegistry::new(
            COMPONENT_REGISTRY_API_VERSION,
            crate::DEFAULT_COMPONENT_MODULE,
        )
        .unwrap();
        registry
            .register(
                ComponentDescriptor::new(export, Arc::new(super::BlankComponent))
                    .with_constructors(vec![ConstructorDescriptor::new(export, Vec::new(), |_| {
                        Ok(ComponentPayload::new(()))
                    })])
                    .with_methods(Vec::new()),
            )
            .unwrap();
        ShellRuntime::new_isolated_with_components(registry.freeze().unwrap()).unwrap()
    };

    let temp = crate::tests::TempTree::new("component-types");
    let root = temp.path();
    let first = root.join("first");
    let second = root.join("second");
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    std::fs::write(first.join("main.js"), "export default class First {}").unwrap();
    std::fs::write(second.join("main.js"), "export default class Second {}").unwrap();
    let first_runtime = runtime("FirstBox");
    let second_runtime = runtime("SecondBox");
    first_runtime.load_app(&first, "main.js").unwrap();
    second_runtime.load_app(&second, "main.js").unwrap();

    let first_types = std::fs::read_to_string(first.join("gpui-kit.d.ts")).unwrap();
    let second_types = std::fs::read_to_string(second.join("gpui-kit.d.ts")).unwrap();
    assert!(first_types.contains("FirstBox"));
    assert!(!first_types.contains("SecondBox"));
    assert!(second_types.contains("SecondBox"));
    assert!(!second_types.contains("FirstBox"));
    assert_eq!(first_types, first_runtime.type_declarations());
    assert_eq!(second_types, second_runtime.type_declarations());
}
