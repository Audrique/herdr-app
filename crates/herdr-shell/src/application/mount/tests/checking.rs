use super::*;

#[gpui::test]
fn runtime_check_returns_the_rendered_description(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let application = TempTree::new("direct-check");
    std::fs::write(
        application.path().join("main.js"),
        r#"
            import { div, View } from "gpui-kit";
            import { Button } from "gpui-base";
            export default class App extends View {
              render(cx) {
                return Button.new("checked").child("checked through the facade");
              }
            }
        "#,
    )
    .expect("application source");

    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let description = context
        .update(|window, cx| {
            runtime.check(
                ApplicationSource::open(application.path()).unwrap(),
                Policy::new(),
                window,
                cx,
            )
        })
        .expect("check application through the high-level facade");

    assert!(description.contains("checked through the facade"));
    let metrics = runtime.metrics().read();
    assert_eq!(metrics.script_renders(), 1);
    assert_eq!(metrics.materializations(), 1);
}

#[gpui::test]
fn runtime_check_materializes_text_views_without_drawing(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let application = TempTree::new("check-text-views");
    std::fs::write(
        application.path().join("main.js"),
        r##"
            import { div, View } from "gpui-kit";
            import { TextView } from "gpui-base";
            export default class App extends View {
              render() {
                return div()
                  .child(TextView.markdown("markdown", "# Markdown"))
                  .child(TextView.html("html", "<p>HTML</p>"));
              }
            }
        "##,
    )
    .expect("application source");
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    // CLI check only constructs elements; no layout or drawing is active.
    let description = context
        .update(|window, cx| {
            runtime.check(
                ApplicationSource::open(application.path()).unwrap(),
                Policy::new(),
                window,
                cx,
            )
        })
        .expect("check TextViews outside the drawing lifecycle");
    assert!(description.contains("# Markdown"));
    assert!(description.contains("<p>HTML</p>"));
}

#[gpui::test]
fn check_uses_the_manifest_that_the_host_inspected(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let application = TempTree::new("check-entry");
    application.write(
        crate::manifest::MANIFEST_FILE,
        r#"{"id":"test.entry","name":"Test","entry":"first.js"}"#,
    );
    application.write(
        "first.js",
        r#"
        import { View } from "gpui-kit";
        export default class extends View { render() { return "the inspected entry"; } }
    "#,
    );
    let source = ApplicationSource::open(application.path()).unwrap();
    assert_eq!(source.manifest().unwrap().entry(), "first.js");
    application.write(
        crate::manifest::MANIFEST_FILE,
        r#"{"id":"test.entry","name":"Changed","entry":"second.js"}"#,
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let description = context
        .update(|window, cx| runtime.check(source, Policy::new(), window, cx))
        .unwrap();
    assert!(description.contains("the inspected entry"));
    assert!(
        ApplicationSource::open(application.path())
            .unwrap_err()
            .to_string()
            .contains("second.js")
    );
}
