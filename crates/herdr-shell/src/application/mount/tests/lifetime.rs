use super::*;
use crate::{
    HostModule,
    tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text},
};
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
    let owner = ShellRuntime::new().unwrap();
    let other = ShellRuntime::new().unwrap();
    let mut context = blank_window(cx);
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
    let fixture = TempTree::new("retained-after-reload");
    fixture.write(
        "main.js",
        r#"
      import { View } from "gpui-kit";
      import { DockArea, Input, InputState } from "gpui-base";
      import { Leaf } from "extension";
      export default class extends View {
        init(_props, cx) {
          DockArea.register_panel("notes", class Notes extends View {
            render() { return "notes"; }
          });
          this.field = InputState.new({value: "owned"});
          this.field.on("change", () => {});
          cx.timer.every(60_000, () => {});
        }
        render() { return Leaf.new("leaf", {}).child(Input.new(this.field)); }
      }
    "#,
    );
    let runtime = isolated_runtime(cx);
    let captured = Rc::new(());
    let builder = Rc::downgrade(&captured);
    let policy = Policy::new()
        .with_host_module(
            HostModule::new("extension").component("Leaf", move |_, _, _| {
                let _keep_alive = &captured;
                gpui::div().into_any_element()
            }),
        )
        .unwrap();
    let tasks = runtime.task_count();
    let mut context = blank_window(cx);
    let (root, retained, live) = context.update(|window, cx| {
        let root = runtime
            .try_load(fixture.path(), policy, window, cx)
            .unwrap();
        let view = root.read(cx).application().unwrap().view.clone();
        let original = view.read(cx).application_generation().unwrap();
        runtime.reload_now(&root, window, cx).unwrap();
        let live = view.read(cx).application_generation().unwrap();
        assert!(!original.is_active());
        assert!(live.is_active());
        (root, view, live)
    });
    draw_view(&mut context, &retained);
    let panel = context.update(|window, cx| {
        let view = retained.read(cx);
        assert!(view.snapshot().is_some());
        let policy = view.policy();
        let name = crate::view::dock::panel_name(policy.application(), "notes");
        let (_call, _) = scope::enter_with_application(
            &runtime,
            window,
            cx,
            ScopePhase::Event,
            Some(retained.clone()),
            policy,
            Some(live.clone()),
        );
        Rc::downgrade(&runtime.panel_script(name).expect("live panel class"))
    });
    assert!(builder.upgrade().is_some(), "reload lost the host module");
    assert_eq!(runtime.entities().len(), 1);
    assert_eq!(runtime.task_count(), tasks + 1);
    context.update(|_, _| drop(root));
    assert!(
        !live.is_active(),
        "the mounted root still owns the live generation after reload"
    );
    assert!(
        runtime.entities().is_empty(),
        "the input and its subscriptions outlived their root"
    );
    assert_eq!(runtime.task_count(), tasks);
    assert!(
        builder.upgrade().is_none(),
        "a frame retained the component builder after root release"
    );
    assert!(
        panel.upgrade().is_none(),
        "the panel class outlived its application"
    );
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

    let runtime = isolated_runtime(cx);
    let mut context = blank_window(cx);
    let source = ApplicationSource::open(root).unwrap();
    let policy =
        Policy::new().with_capabilities(source.manifest().unwrap().capabilities(root, data.path()));
    let view = context
        .update(|window, cx| load_view_with_policy(&runtime, &source, policy, window, cx))
        .unwrap();
    draw_view(&mut context, &view);
    assert!(snapshot_text(&mut context, &view).contains("pending"));
    context.run_until_parked();
    draw_view(&mut context, &view);

    let settled = snapshot_text(&mut context, &view);
    assert!(
        settled.contains("loaded through plugin policy"),
        "async init did not invalidate its own view: {settled}"
    );
}

#[gpui::test]
fn shared_code_keeps_the_host_and_session_of_each_mount_on_reload(cx: &mut TestAppContext) {
    use crate::HostValue;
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
    let runtime = ShellRuntime::new().unwrap();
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

#[gpui::test]
fn reloading_a_copy_removes_only_its_overlays(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new().unwrap();
    let (host, context) = crate::tests::window::shell_root(cx);
    let source = TempTree::new("overlay-owners");
    let write = |init: &str| {
        source.write(
            "main.js",
            format!(
                r#"import {{ View, div }} from "gpui-kit";
                export default class extends View {{
                    init() {{ {init} }}
                    render() {{ return div(); }}
                }}"#
            ),
        );
    };
    let mount = |init: &str, window: &mut Window, cx: &mut App| {
        write(init);
        runtime
            .try_load(source.path(), Policy::new(), window, cx)
            .unwrap()
    };
    let (first, second, before, top) = context.update(|window, cx| {
        let before = cx.focus_handle();
        before.focus(window, cx);
        let first = mount(
            "window.open_sheet(() => div()); window.open_dialog(() => div())",
            window,
            cx,
        );
        let second = mount("window.open_dialog(() => div())", window, cx);
        let top = host.read(cx).topmost_dialog().unwrap().entity_id();
        assert_eq!(host.read(cx).dialog_count(), 2);
        (first, second, before, top)
    });
    context.update(|window, cx| {
        write("window.open_dialog(() => div()); throw Error('failed init')");
        assert!(runtime.reload_now(&first, window, cx).is_err());
        window.draw(cx).clear(cx);
        assert!(host.read(cx).sheet().is_some());
        assert_eq!(host.read(cx).dialog_count(), 2);
        assert_eq!(host.read(cx).topmost_dialog().unwrap().entity_id(), top);

        write("");
        runtime.reload_now(&first, window, cx).unwrap();
        window.draw(cx).clear(cx);
        let shell = host.read(cx);
        assert!(shell.sheet().is_none(), "retired sheet survived reload");
        assert_eq!(shell.dialog_count(), 1);
        assert_eq!(shell.topmost_dialog().unwrap().entity_id(), top);
    });
    context.simulate_keystrokes("escape");
    context.update(|window, cx| {
        assert_eq!(window.focused(cx), Some(before));
        let owner = &second.read(cx).application().unwrap().view;
        assert!(owner.read(cx).application_generation().unwrap().is_active());
    });
}
