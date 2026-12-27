use crate::{HostModule, HostValue, Policy, tests::window::Probe};
use gpui::{IntoElement as _, ParentElement as _, TestAppContext};
use std::cell::RefCell;
use std::rc::Rc;

#[gpui::test]
fn component_is_imported_by_name_and_receives_an_explicit_id(cx: &mut TestAppContext) {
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
    let policy = Policy::new()
        .with_host_module(module)
        .expect("component module");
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
    let tree = Probe::new(cx, "host-body.js", source, policy).draw();
    assert!(
        tree.contains("module_component mail.Body \"message-body\""),
        "{tree}"
    );
    assert!(tree.contains("html"), "props missing from dump: {tree}");
    assert!(tree.contains("text \"fallback\""), "child missing: {tree}");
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
}

#[gpui::test]
fn component_requires_an_explicit_string_id(cx: &mut TestAppContext) {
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
        let module =
            HostModule::new("mail").component("Body", |_, _, _| gpui::div().into_any_element());
        let policy = Policy::new().with_host_module(module).unwrap();
        let mut probe = Probe::new(cx, name, &source, policy);
        let message = probe
            .context
            .update(|window, cx| {
                let object = probe.view.read(cx).object().clone();
                probe
                    .runtime
                    .render_to_spec(&object, Some(probe.view.clone()), window, cx)
            })
            .unwrap_err()
            .to_string();
        assert!(
            message.contains("non-empty string id"),
            "unexpected error for {expression}: {message}"
        );
    }
}

#[gpui::test]
fn revoking_a_component_module_releases_its_builder_while_the_view_lives(cx: &mut TestAppContext) {
    let retained = Rc::new(());
    let captured = retained.clone();
    let policy = Policy::new()
        .with_host_module(
            HostModule::new("extension").component("Leaf", move |_, _, _| {
                let _keep_alive = &captured;
                gpui::div().into_any_element()
            }),
        )
        .expect("component module");

    let mut probe = Probe::new(
        cx,
        "extension.js",
        r#"
import { View } from "gpui-kit";
import { Leaf } from "extension";
export default class Extension extends View {
  render() { return Leaf.new("leaf", {}); }
}
"#,
        policy,
    );
    probe.draw();
    assert_eq!(Rc::strong_count(&retained), 2);

    probe
        .context
        .update(|_, cx| probe.view.read(cx).policy().revoke_modules());
    assert_eq!(
        Rc::strong_count(&retained),
        1,
        "a live snapshot must not retain a revoked component factory"
    );
}
