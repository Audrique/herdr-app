mod checking;
mod lifetime;

use super::*;
use crate::tests::TempTree;
use gpui::{TestAppContext, VisualTestContext};
use std::ops::Deref as _;

#[gpui::test]
fn default_runtime_global_does_not_retain_the_runtime(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let runtime = cx
        .update(ShellRuntime::new)
        .expect("default application runtime");
    let weak = Rc::downgrade(&runtime);

    drop(runtime);

    assert!(
        weak.upgrade().is_none(),
        "the App global must not keep an otherwise unowned runtime alive"
    );
    assert!(cx.update(|cx| ShellRuntime::global(cx)).is_none());

    let replacement = cx
        .update(ShellRuntime::new)
        .expect("a dead default runtime can be replaced");
    let installed = cx.update(|cx| ShellRuntime::global(cx).expect("replacement runtime"));
    assert!(Rc::ptr_eq(&replacement, &installed));
}

#[gpui::test]
fn the_mounted_runtime_owns_reload_refresh_and_watch(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let application = TempTree::new("direct-load");
    std::fs::write(
        application.path().join("main.js"),
        r#"
            import { div, View } from "gpui-kit";
            export default class App extends View {
              render(cx) { return "loaded"; }
            }
        "#,
    )
    .expect("application source");

    let runtime = cx
        .update(ShellRuntime::new)
        .expect("default application runtime");
    let installed = cx.update(|cx| ShellRuntime::global(cx).expect("installed runtime"));
    assert!(Rc::ptr_eq(&runtime, &installed));
    let duplicate = cx.update(ShellRuntime::new);
    assert!(
        duplicate
            .as_ref()
            .is_err_and(|error| error.to_string().contains("new_isolated")),
        "constructing a second default runtime must not silently replace the first"
    );

    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let root = context.update(|window, cx| {
        runtime
            .try_load(application.path(), Policy::new(), window, cx)
            .unwrap()
    });
    context.update(|_, cx| {
        assert_eq!(root.read(cx).dialog_count(), 0);
        assert!(
            root.read(cx)
                .content()
                .clone()
                .downcast::<ScriptView>()
                .is_ok()
        );
    });
    let watch = context
        .update(|window, cx| runtime.watch(&root, window, cx))
        .expect("loaded root retains its source metadata");
    drop(watch);
    context
        .update(|_, cx| runtime.refresh(&root, cx))
        .expect("loaded root can be refreshed without exposing ScriptView");

    context
        .update(|window, cx| runtime.reload_now(&root, window, cx))
        .expect("the owner can reload the mounted application");

    let other = ShellRuntime::new_isolated().expect("other runtime");
    std::fs::write(
        application.path().join("main.js"),
        "throw new Error('foreign load')",
    )
    .unwrap();
    context.update(|window, cx| {
        for result in [
            other.refresh(&root, cx),
            other.watch(&root, window, cx).map(drop),
            other.reload_now(&root, window, cx),
        ] {
            let error = result.expect_err("the other runtime must reject this root");
            assert!(
                error.to_string().contains("different gpui-shell runtime"),
                "{error:#}"
            );
        }
    });
}

#[gpui::test]
fn runtime_try_load_preserves_the_structured_script_error(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let application = TempTree::new("direct-try-load-error");
    std::fs::write(application.path().join("main.js"), "this is not javascript")
        .expect("broken source");

    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let error = context
        .update(|window, cx| runtime.try_load(application.path(), Policy::new(), window, cx))
        .expect_err("try_load must not replace a structured error with a view");
    assert!(
        error.to_string().contains("main.js"),
        "the source path must survive: {error:#}"
    );
}

#[gpui::test]
fn the_manifest_selects_an_entry_without_granting_its_requests(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let application = TempTree::new("direct-manifest-load");
    std::fs::write(
        application.path().join(crate::manifest::MANIFEST_FILE),
        r#"{
            "id": "com.example.direct-load",
            "name": "Direct load",
            "entry": "application.js",
            "capabilities": {
                "network": { "hosts": ["api.example.com"] },
                "process": { "exit": true }
            }
        }"#,
    )
    .expect("application manifest");
    std::fs::write(
        application.path().join("application.js"),
        r#"
            import { div, View } from "gpui-kit";
            export default class App extends View {
              render() { return "manifest entry loaded"; }
            }
        "#,
    )
    .expect("application source");

    let runtime = cx
        .update(ShellRuntime::new)
        .expect("default application runtime");
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let root = context.update(|window, cx| {
        runtime
            .try_load(application.path(), Policy::new(), window, cx)
            .unwrap()
    });
    let policy = context.update(|_, cx| {
        let view = root
            .read(cx)
            .content()
            .clone()
            .downcast::<ScriptView>()
            .expect("manifest entry view");
        view.read(cx).policy()
    });
    assert!(
        !Rc::ptr_eq(&policy, &crate::host::policy::default()),
        "each loaded application needs its own task-cancellation identity"
    );
    assert!(
        !policy.capabilities().may_exit(),
        "a manifest requests capabilities; try_load must not approve them"
    );
    assert!(
        !policy.capabilities().may_reach("api.example.com"),
        "only the policy supplied by the host can grant permissions"
    );
}

#[gpui::test]
fn runtime_load_cancels_tasks_when_initialization_fails(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let application = TempTree::new("failed-load-tasks");
    std::fs::write(
        application.path().join("main.js"),
        r#"
            import { div, View } from "gpui-kit";
            export default class Broken extends View {
              init(_props, cx) {
                cx.timer.every(1_000, () => {});
                throw new Error("initialization failed");
              }
              render(cx) { throw new Error("unreachable"); }
            }
        "#,
    )
    .expect("application source");

    let runtime = cx
        .update(ShellRuntime::new)
        .expect("default application runtime");
    let tasks_before = crate::quickjs::task_count();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let error = context
        .update(|window, cx| runtime.try_load(application.path(), Policy::new(), window, cx))
        .expect_err("init failed");
    assert!(
        format!("{error:#}").contains("initialization failed"),
        "{error:#}"
    );
    assert_eq!(
        crate::quickjs::task_count(),
        tasks_before,
        "tasks started before initialization failed must be cancelled"
    );
}
