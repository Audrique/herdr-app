use super::*;

#[gpui::test]
fn checking_describes_native_controls_and_rich_text_without_drawing(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let application = TempTree::new("direct-check");
    application.write(
        "main.js",
        r##"
        import { div, View } from "gpui-kit";
        import { Button, TextView } from "gpui-base";
        export default class App extends View {
            render() {
                return div()
                    .child(Button.new("checked").child("checked through the facade"))
                    .child(TextView.markdown("markdown", "# Markdown"))
                    .child(TextView.html("html", "<p>HTML</p>"));
            }
        }
    "##,
    );
    let runtime = ShellRuntime::new().expect("runtime");
    let source = ApplicationSource::open(application.path()).unwrap();
    let description = crate::tests::window::blank_window(cx)
        .update(|window, cx| runtime.check(source, Policy::new(), window, cx))
        .expect("check without drawing");
    for expected in ["checked through the facade", "# Markdown", "<p>HTML</p>"] {
        assert!(description.contains(expected), "{description}");
    }
    let metrics = runtime.metrics().read();
    assert_eq!(metrics.script_renders(), 1);
    assert_eq!(metrics.materializations(), 1);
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
    let runtime = ShellRuntime::new().unwrap();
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
