use crate::tests::render::render_spec;
use crate::tests::window::isolated_runtime;
use gpui::TestAppContext;

#[gpui::test]
fn an_external_link_survives_the_script_render(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { Link } from "gpui-base";
export default class ExternalLink extends View {
  render() {
    return Link.new("authorize")
      .href("https://example.com/device")
      .child("Open authorization");
  }
}
"#;
    let view_type = runtime
        .load_source("external-link.js", source)
        .expect("load");
    let tree = render_spec(cx, &runtime, &view_type).expect("render");

    assert!(tree.contains("Link \"authorize\""), "missing Link: {tree}");
    assert!(
        tree.contains(":href[Str(\"https://example.com/device\")]"),
        "missing external target: {tree}"
    );
}

#[gpui::test]
fn an_external_link_requires_a_parseable_http_origin(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
import { div, View } from "gpui-kit";
import { Link } from "gpui-base";
export default class InvalidExternalLink extends View {
  render() { return Link.new("broken").href("https://"); }
}
"#;
    let view_type = runtime
        .load_source("invalid-external-link.js", source)
        .expect("load");
    let error = render_spec(cx, &runtime, &view_type)
        .expect_err("a URL without an origin must be refused at the call site");
    assert!(
        error.to_string().contains("absolute HTTP(S) URL"),
        "unexpected error: {error}"
    );
}

#[test]
fn link_typings_expose_a_real_external_target() {
    let types = crate::typings::type_declarations(&crate::FrozenComponentRegistry::default());
    assert!(types.contains("export const Link: ComponentType;"));
    assert!(types.contains("href<Self extends Element>(this: Self, url: string): Self;"));
}
