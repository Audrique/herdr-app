use crate::host::policy::Policy;
use crate::tests::render::render_error;
use crate::tests::window::{blank_window, draw_view};
use crate::{HostModule, HostValue, ScriptView, ShellRuntime};
use gpui::{AppContext as _, IntoElement as _, ParentElement as _, TestAppContext};
use std::cell::RefCell;
use std::rc::Rc;

#[gpui::test]
fn component_is_imported_by_name_and_receives_an_explicit_id(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let received = Rc::new(RefCell::new(None));
    let received_by_builder = received.clone();
    let module = HostModule::new("mail").component("Body", move |mut args, _, _| {
        *received_by_builder.borrow_mut() = Some((
            args.id().to_owned(),
            args.props().clone(),
            args.children().len(),
        ));
        gpui::div()
            .children(args.take_children())
            .into_any_element()
    });
    crate::host::policy::set_default(
        Policy::new()
            .with_host_module(module)
            .expect("component module"),
    );

    let runtime = ShellRuntime::new_isolated().expect("runtime");
    cx.update(|cx| runtime.set_global(cx));
    let source = r#"
import { div, View } from "gpui-kit";
import { Body } from "mail";

export default class HostBody extends View {
  render() {
    return Body.new("message-body", { html: "<strong>Hello</strong>", zoom: 1.25 })
      .child(div().child("fallback"));
  }
}

"#;
    let view_type = runtime.load_source("host-body.js", source).expect("load");
    let mut context = blank_window(cx);
    let object = context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");
    let tree = context
        .update(|window, cx| runtime.render_to_spec(&object, None, window, cx))
        .expect("render");

    assert!(
        tree.contains("module_component mail.Body \"message-body\""),
        "{tree}"
    );
    assert!(tree.contains("html"), "props missing from dump: {tree}");
    assert!(tree.contains("text \"fallback\""), "child missing: {tree}");
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime, object)));
    draw_view(&mut context, &view);
    assert_eq!(
        received.borrow().as_ref().map(|(_, _, children)| *children),
        Some(1),
        "the host owns the materialized children",
    );
    assert_eq!(
        received.borrow().as_ref().map(|(id, _, _)| id.as_str()),
        Some("message-body"),
    );
    assert_eq!(
        received
            .borrow()
            .as_ref()
            .and_then(|(_, props, _)| props.get("zoom"))
            .and_then(HostValue::as_number),
        Some(1.25),
    );
    crate::host::policy::set_default(Policy::new());
}

#[gpui::test]
fn component_requires_an_explicit_string_id(cx: &mut TestAppContext) {
    crate::host::policy::set_default(
        Policy::new()
            .with_host_module(
                HostModule::new("mail").component("Body", |_, _, _| gpui::div().into_any_element()),
            )
            .expect("component module"),
    );

    for (name, expression) in [
        ("missing-component-id.js", "Body.new()"),
        ("numeric-component-id.js", "Body.new(42, {})"),
    ] {
        let source = format!(
            r#"
import {{ View }} from "gpui-kit";
import {{ Body }} from "mail";
export default class InvalidBody extends View {{
  render() {{ return {expression}; }}
}}
"#,
        );
        let message = render_error(cx, name, &source);
        assert!(
            message.contains("non-empty string id"),
            "unexpected error for {expression}: {message}"
        );
    }

    crate::host::policy::set_default(Policy::new());
}

#[gpui::test]
fn revoking_a_component_module_releases_its_builder_while_the_view_lives(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let retained = Rc::new(());
    let captured = retained.clone();
    crate::host::policy::set_default(
        Policy::new()
            .with_host_module(
                HostModule::new("extension").component("Leaf", move |_, _, _| {
                    let _keep_alive = &captured;
                    gpui::div().into_any_element()
                }),
            )
            .expect("component module"),
    );

    let runtime = ShellRuntime::new_isolated().expect("runtime");
    cx.update(|cx| runtime.set_global(cx));
    let view_type = runtime
        .load_source(
            "extension.js",
            r#"
import { View } from "gpui-kit";
import { Leaf } from "extension";
export default class Extension extends View {
  render() { return Leaf.new("leaf", {}); }
}
"#,
        )
        .expect("load");
    let mut context = blank_window(cx);
    let view = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate");
    draw_view(&mut context, &view);
    assert_eq!(Rc::strong_count(&retained), 2);

    crate::clear_exported_modules();
    assert_eq!(
        Rc::strong_count(&retained),
        1,
        "a live snapshot must not retain a revoked component factory"
    );
    drop(view);
    crate::host::policy::set_default(Policy::new());
}
