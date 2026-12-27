use crate::tests::render::render_spec;
use crate::tests::window::isolated_runtime;
use gpui::TestAppContext;

#[gpui::test]
fn motion_policies_survive_the_script_render(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let source = r#"
        import { View, div } from "gpui-kit";
        export default class extends View {
            render() {
                let fromReads = 0, labelReads = 0;
                const view = div().id("indicator").w(320).left(48)
                    .transition("width", { duration: 180, delay: 20, easing: "ease-out" })
                    .spring("left", { response: 250, damping: 0.85, epsilon: 0.25 })
                    .loop("opacity", { get from() { fromReads++; return 0; }, to: 1 });
                const frames = ["first", "second"];
                Object.defineProperty(frames, "0", { get() { labelReads++; return "first"; } });
                return view.child(div().frames(frames)).child("reads=" + fromReads + "/" + labelReads);
            }
        }
    "#;
    let view_type = runtime.load_source("motion", source).expect("load");
    let tree = render_spec(cx, &runtime, &view_type).expect("render");
    for expected in [
        ":transition(width, 180ms, 20ms, ease-out)",
        ":spring(left, 250ms, 0.85, 0.25)",
        "reads=1/1",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
}

#[gpui::test]
fn motion_rejects_bad_fields_before_native_layout(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let mut accepted = Vec::new();
    for (index, (call, expected)) in [
        (
            r#"transition("padding", 120)"#,
            "opacity, width, height, left or top",
        ),
        (
            r#"transition("opacity", { easing: "bounce" })"#,
            "linear, ease-in, ease-out or ease-in-out",
        ),
        (
            r#"transition("opacity", { duration: NaN })"#,
            "duration must be a finite non-negative number",
        ),
        (
            r#"transition("opacity", { duration: 120, delay: -1 })"#,
            "delay must be a finite non-negative number",
        ),
        (
            r#"spring("left", { damping: -0.1 })"#,
            "damping must be a finite non-negative number",
        ),
        (
            r#"spring("left", { epsilon: 0 })"#,
            "epsilon must be a finite positive number",
        ),
        (r#"spring("left", { damping: 1e100 })"#, "damping"),
        (r#"spring("left", { epsilon: 1e-100 })"#, "epsilon"),
        (r#"loop("width", { from: NaN, to: 1 })"#, "from"),
        (r#"loop("width", { from: 1, to: 1e100 })"#, "to"),
        (r#"frames([, "second"])"#, "array of strings"),
    ]
    .into_iter()
    .enumerate()
    {
        let source = format!(
            r#"
            import {{ View, div }} from "gpui-kit";
            export default class extends View {{
                render() {{ return div().{call}; }}
            }}
        "#
        );
        let view_type = runtime
            .load_source(&format!("motion-{index}"), &source)
            .expect("load");
        match render_spec(cx, &runtime, &view_type) {
            Ok(_) => accepted.push(call),
            Err(error) => assert!(error.to_string().contains(expected), "{call}: {error}"),
        }
    }
    assert!(accepted.is_empty(), "unexpectedly accepted: {accepted:?}");
}
