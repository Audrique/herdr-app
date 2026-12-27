use super::*;
use gpui::IntoElement as _;

#[gpui::test]
fn only_the_mounting_runtime_can_begin_closing_a_root(cx: &mut TestAppContext) {
    use std::time::Instant;

    cx.update(crate::init);
    let fixture = TempTree::new("root-owner");
    fixture.write(
        "main.js",
        r#"
      import { View, div } from "gpui-kit";
      export default class extends View { render() { return div(); } }
    "#,
    );
    let owner = ShellRuntime::new_isolated().unwrap();
    let other = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| {
        let root = owner
            .try_load(fixture.path(), Policy::new(), window, cx)
            .unwrap();
        let view = &root.read(cx).application().unwrap().view;
        let generation = view.read(cx).application_generation().unwrap();
        other.close_now(&root, Instant::now(), window, cx);
        assert!(generation.is_active(), "a foreign close retired the owner");
        assert!(generation.close_deadline.get().is_none());
        owner.close_now(&root, Instant::now(), window, cx);
        assert!(!generation.is_active());
    });
}

#[gpui::test]
fn releasing_a_reloaded_root_retires_the_live_view_even_if_a_frame_retains_it(
    cx: &mut TestAppContext,
) {
    cx.update(crate::init);
    let fixture = TempTree::new("retained-after-reload");
    fixture.write(
        "main.js",
        r#"
      import { View } from "gpui-kit";
      import { Input, InputState } from "gpui-base";
      export default class extends View {
        init(_props, cx) {
          this.field = InputState.new({value: "owned"});
          this.field.on("change", () => {});
          cx.timer.every(60_000, () => {});
        }
        render() { return Input.new(this.field); }
      }
    "#,
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let tasks = crate::quickjs::task_count();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let (root, retained, live) = context.update(|window, cx| {
        let root = runtime
            .try_load(fixture.path(), Policy::new(), window, cx)
            .unwrap();
        let view = root.read(cx).application().unwrap().view.clone();
        let original = view.read(cx).application_generation().unwrap();
        runtime.reload_now(&root, window, cx).unwrap();
        let live = view.read(cx).application_generation().unwrap();
        assert!(!original.is_active());
        assert!(live.is_active());
        (root, view, live)
    });
    assert_eq!(runtime.entities().len(), 1);
    assert_eq!(crate::quickjs::task_count(), tasks + 1);
    context.update(|_, _| drop(root));
    assert!(
        !live.is_active(),
        "the mounted root still owns the live generation after reload"
    );
    assert!(
        runtime.entities().is_empty(),
        "the input and its subscriptions outlived their root"
    );
    assert_eq!(crate::quickjs::task_count(), tasks);
    context.update(|_, cx| assert!(!retained.read(cx).is_dirty()));
}

#[gpui::test]
fn async_init_retains_the_selected_policy_and_notifies_its_view(cx: &mut TestAppContext) {
    let plugins = TempTree::new("async-init");
    let data = TempTree::new("async-init-data");
    let manifest = r#"{
        "id": "com.example.async-init",
        "name": "Async Init",
        "version": "1.0.0",
        "entry": "main.js",
        "capabilities": {
            "fs": { "read": ["${pluginDir}"] }
        }
    }"#;
    let root = plugins.path();
    plugins.write(crate::manifest::MANIFEST_FILE, manifest);
    std::fs::write(root.join("message.txt"), "loaded through plugin policy")
        .expect("write fixture");
    std::fs::write(
        root.join("main.js"),
        r#"
            import { div, View } from "gpui-kit";
            import { v_flex } from "gpui-base";
            import * as fs from "fs/promises";
            export default class Panel extends View {
              init(_props, cx) {
                this.message = "pending";
                cx.spawn(async (cx) => {
                  this.message = await fs.readFile("message.txt", "utf8");
                  cx.notify();
                });
              }
              render(cx) { return v_flex().child(this.message); }
            }
        "#,
    )
    .expect("write script");

    cx.update(crate::init);
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    cx.update(|cx| runtime.set_global(cx));
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let source = ApplicationSource::open(root).unwrap();
    let policy =
        Policy::new().with_capabilities(source.manifest().unwrap().capabilities(root, data.path()));
    let view = context
        .update(|window, cx| load_view_with_policy(&runtime, &source, policy, window, cx))
        .unwrap();
    draw(&mut context, &view);
    assert!(snapshot_text(&mut context, &view).contains("pending"));
    context.run_until_parked();
    draw(&mut context, &view);

    let settled = snapshot_text(&mut context, &view);
    assert!(
        settled.contains("loaded through plugin policy"),
        "async init did not invalidate its own view: {settled}"
    );
}

fn draw(context: &mut VisualTestContext, view: &Entity<ScriptView>) {
    let view = view.clone();
    context.draw(
        gpui::Point::default(),
        gpui::size(gpui::px(400.), gpui::px(300.)),
        move |_, _| view.into_any_element(),
    );
}

fn snapshot_text(context: &mut VisualTestContext, view: &Entity<ScriptView>) -> String {
    context.update(|_, cx| {
        view.read(cx)
            .snapshot()
            .map(crate::RenderSnapshot::debug_tree)
            .unwrap_or_default()
    })
}

#[gpui::test]
fn shared_code_keeps_the_host_and_session_of_each_mount_on_reload(cx: &mut TestAppContext) {
    use crate::{HostModule, HostValue};
    use std::cell::RefCell;

    cx.update(crate::init);
    let fixture = TempTree::new("copy-policy");
    fixture.write(
        "main.js",
        r#"
        import { View } from "gpui-kit";
        import { visit } from "fixture";
        export default class extends View {
            init() {
                sessionStorage.setItem("owner", visit(sessionStorage.getItem("owner") ?? "fresh"));
            }
            render() { return "ready"; }
        }"#,
    );
    let runtime = ShellRuntime::new_isolated().unwrap();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let policy = |name: &'static str| {
        let seen = seen.clone();
        Policy::new()
            .with_host_module(HostModule::new("fixture").function("visit", move |args| {
                seen.borrow_mut().push((name, args.string(0)?.to_owned()));
                Ok(HostValue::from(name))
            }))
            .unwrap()
    };
    cx.add_empty_window().update(|window, cx| {
        let first = runtime
            .try_load(fixture.path(), policy("one"), window, cx)
            .unwrap();
        let second = runtime
            .try_load(fixture.path(), policy("two"), window, cx)
            .unwrap();
        assert!(
            runtime
                .try_load(fixture.path(), Policy::new(), window, cx)
                .is_err()
        );
        runtime.reload_now(&first, window, cx).unwrap();
        runtime.reload_now(&second, window, cx).unwrap();
    });
    assert_eq!(
        *seen.borrow(),
        [
            ("one", "fresh".to_owned()),
            ("two", "fresh".to_owned()),
            ("one", "one".to_owned()),
            ("two", "two".to_owned()),
        ]
    );
}
