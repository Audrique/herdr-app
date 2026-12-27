use crate::host::policy::Policy;
use crate::tests::window::{blank_window, draw_view, isolated_runtime, snapshot_text};
use crate::{ScriptView, ShellRuntime};
use gpui::{AppContext as _, TestAppContext, VisualTestContext};
use std::rc::Rc;

/// Hot reload has to pick up a change in an imported module, not only in the
/// entry point. QuickJS caches an evaluated module by name and an ES module
/// cannot be unloaded, so a naive reload re-evaluates `main.js` against the
/// first version of everything it imports — and looks like it worked.
#[gpui::test]
fn a_reload_picks_up_a_change_in_an_imported_module(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let temp = crate::tests::TempTree::new("reload");
    let directory = temp.path();

    std::fs::write(
        directory.join("main.js"),
        r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";
import { caption } from "./caption.js";

export default class Reloading extends View {
  render(cx) {
    return v_flex().child(caption());
  }
}
"#,
    )
    .expect("write main");
    std::fs::write(
        directory.join("caption.js"),
        "export const caption = () => \"before\";\n",
    )
    .expect("write caption");

    let mut context = blank_window(cx);

    let render = |context: &mut VisualTestContext| {
        let view_type = runtime.load_app(directory, "main.js").expect("load");
        let object = context
            .update(|window, cx| runtime.instantiate(&view_type, window, cx))
            .expect("instantiate");
        context.update(|window, cx| {
            runtime
                .render_to_spec(&object, None, window, cx)
                .expect("render")
        })
    };

    assert!(render(&mut context).contains("before"));

    std::fs::write(
        directory.join("caption.js"),
        "export const caption = () => \"after\";\n",
    )
    .expect("rewrite caption");

    let reloaded = render(&mut context);
    assert!(
        reloaded.contains("after"),
        "the imported module was served from the cache:\n{reloaded}"
    );
}

#[gpui::test]
fn oversized_entry_and_imported_modules_are_refused(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let temp = crate::tests::TempTree::new("module-limit");
    let directory = temp.path();

    let entry = directory.join("main.js");
    let file = std::fs::File::create(&entry).expect("entry module");
    file.set_len(8 * 1024 * 1024 + 1).expect("sparse entry");
    let error = runtime
        .load_app(directory, "main.js")
        .expect_err("oversized entry module must fail");
    assert!(error.to_string().contains("module") && error.to_string().contains("limit"));

    std::fs::write(&entry, "import './huge.js'; export default class Panel {};")
        .expect("entry module");
    let imported = std::fs::File::create(directory.join("huge.js")).expect("imported module");
    imported
        .set_len(8 * 1024 * 1024 + 1)
        .expect("sparse import");
    let error = runtime
        .load_app(directory, "main.js")
        .expect_err("oversized imported module must fail");
    assert!(error.to_string().contains("module") && error.to_string().contains("limit"));
}

/// An embedded runtime reloads on a save, with no host doing anything but
/// asking for it once.
///
/// The binary has `--watch` because the person running it is the person
/// editing. A host that embeds the runtime has no flag to offer, so a debug
/// build simply *is* the development build — and this is the test that says so,
/// since the behaviour is otherwise invisible until someone saves a file.
#[gpui::test]
fn an_embedded_runtime_reloads_when_a_source_changes(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let temp = crate::tests::TempTree::new("watch");
    let directory = temp.path();
    let source = |caption: &str| {
        format!(
            "import {{ div, View }} from \"gpui-kit\";\n\
             import {{ v_flex }} from \"gpui-base\";\n\
             export default class Panel extends View {{\n\
               render() {{ return v_flex().child(\"{caption}\"); }}\n\
             }}\n"
        )
    };
    std::fs::write(directory.join("main.js"), source("before")).expect("writing main.js");

    let view_type = runtime.load_app(directory, "main.js").expect("load");
    let mut context = blank_window(cx);

    let view = context.update(|window, cx| {
        let object = runtime
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime.clone(), object));
        // Exercise the watcher itself in both debug and release test builds.
        let watch = crate::application::watch::Watcher::start(
            &view,
            directory.to_owned(),
            "main.js",
            window,
            cx,
        )
        .expect("watch");
        watch.forget();
        view
    });

    let description = |context: &mut VisualTestContext| snapshot_text(context, &view);

    draw_view(&mut context, &view);
    assert!(description(&mut context).contains("before"));

    // The watcher compares modification stamps, so the file has to look older
    // than the write that follows it — a test that runs inside one filesystem
    // tick would otherwise see nothing change.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(directory.join("main.js"), source("after")).expect("rewriting main.js");

    // Two polls, with real time in between. The poll interval is on the
    // executor's clock, which `advance_clock` moves; the debounce is measured
    // against the wall, because it is absorbing a burst of saves from an editor
    // rather than counting frames. So the first poll notices the change and the
    // second one — after the tree has been still for the debounce window —
    // reports it.
    let settle = |context: &mut VisualTestContext| {
        context
            .executor()
            .advance_clock(crate::application::watch::POLL_INTERVAL * 2);
        context.run_until_parked();
    };
    settle(&mut context);
    std::thread::sleep(std::time::Duration::from_millis(250));
    settle(&mut context);

    draw_view(&mut context, &view);

    assert!(
        description(&mut context).contains("after"),
        "a saved change should have reached the view without anyone asking: {}",
        description(&mut context)
    );
}

/// Replacement init runs before the root swaps its object, so nested creation
/// must take provenance from the replacement object rather than the old root.
/// Committing the reload retires the old child's snapshots and token alias.
#[gpui::test]
fn hot_reload_keeps_replacement_children_and_retires_old_snapshots_and_aliases(
    cx: &mut TestAppContext,
) {
    let runtime = isolated_runtime(cx);
    let temp = crate::tests::TempTree::new("nested-reload");
    let directory = temp.path();
    let source = |caption: &str, probe_stale_token: bool| {
        let probe = if probe_stale_token {
            "this.probe = []; try { globalThis.__view_set_props(0, {}); } catch (_) { this.probe.push('update-refused'); } try { globalThis.__view_release(0); } catch (_) { this.probe.push('release-refused'); }"
        } else {
            "this.probe = [];"
        };
        format!(
            "import {{ div, View }} from \"gpui-kit\";\n\
             import {{ v_flex }} from \"gpui-base\";\n\
             class Child extends View {{ render() {{ return \"{caption}\"; }} }}\n\
             export default class Parent extends View {{\n\
               init(_props, cx) {{ this.child = cx.new(Child); {probe} }}\n\
               render(cx) {{ if ({probe_stale_token}) {{ try {{ globalThis.__child_view(0); }} catch (_) {{ this.probe.push('mount-refused'); }} }} return v_flex().child(this.child).child(this.probe.join(',')); }}\n\
             }}\n"
        )
    };
    std::fs::write(directory.join("main.js"), source("old child", false)).expect("initial source");

    let view_type = runtime.load_app(directory, "main.js").expect("load");
    let mut context = blank_window(cx);
    let parent = context
        .update(|window, cx| runtime.instantiate_view(&view_type, window, cx))
        .expect("instantiate parent");
    draw_view(&mut context, &parent);
    let mounted_child = |context: &mut VisualTestContext| {
        context.update(|_, cx| {
            let snapshot = parent.read(cx).snapshot().expect("parent snapshot");
            (0..snapshot.len() as u32)
                .filter_map(|id| snapshot.arena().node(id))
                .find_map(|node| match node.component() {
                    Some(crate::view::spec::Component::ChildView(child)) => {
                        Some(child.view().clone())
                    }
                    _ => None,
                })
                .expect("mounted child")
        })
    };
    let old_child = mounted_child(&mut context);
    assert_eq!(runtime.entities().len(), 1);
    assert_eq!(runtime.nested_view_alias_count(), 1);

    std::fs::write(directory.join("main.js"), source("replacement child", true))
        .expect("replacement source");
    context
        .update(|window, cx| {
            crate::application::watch::reload(&parent, directory, "main.js", window, cx)
        })
        .expect("reload");

    assert!(
        context.update(|_, cx| old_child.read(cx).snapshot().is_none()),
        "application retirement left the old mounted child snapshot live"
    );
    assert_eq!(
        runtime.entities().len(),
        1,
        "only the replacement child lives"
    );
    assert_eq!(
        runtime.nested_view_alias_count(),
        1,
        "the old opaque token alias survived application release"
    );

    draw_view(&mut context, &parent);
    let replacement = mounted_child(&mut context);
    let tree = snapshot_text(&mut context, &replacement);
    assert!(tree.contains("replacement child"), "{tree}");
    let parent_tree = snapshot_text(&mut context, &parent);
    assert!(parent_tree.contains("update-refused"), "{parent_tree}");
    assert!(parent_tree.contains("release-refused"), "{parent_tree}");
    assert!(parent_tree.contains("mount-refused"), "{parent_tree}");
}

#[gpui::test]
fn reload_replaces_old_tasks_and_rolls_back_failed_new_tasks(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let temp = crate::tests::TempTree::new("reload-tasks");
    let directory = temp.path();

    let source = |caption: &str| {
        format!(
            "import {{ div, View }} from \"gpui-kit\";\n\
             export default class Panel extends View {{\n\
               init(_props, cx) {{ cx.timer.every(60_000, () => {{}}); }}\n\
               render(cx) {{ return \"{caption}\"; }}\n\
             }}\n"
        )
    };
    std::fs::write(directory.join("main.js"), source("first")).expect("initial source");

    let mut context = blank_window(cx);
    let baseline = crate::quickjs::task_count();
    let view = context.update(|window, cx| {
        let policy = Rc::new(Policy::default());
        let (_scope, _) = crate::runtime::scope::enter_with_runtime(
            &runtime,
            window,
            cx,
            crate::runtime::scope::ScopePhase::Task,
            None,
            policy.clone(),
        );
        let view_type = runtime.load_app(directory, "main.js").expect("load");
        runtime
            .instantiate_view_with_policy(&view_type, policy, window, cx)
            .expect("instantiate")
    });
    assert_eq!(crate::quickjs::task_count(), baseline + 1);

    std::fs::write(directory.join("main.js"), source("second")).expect("replacement source");
    context
        .update(|window, cx| {
            crate::application::watch::reload(&view, directory, "main.js", window, cx)
        })
        .expect("successful reload");
    assert_eq!(
        crate::quickjs::task_count(),
        baseline + 1,
        "the old instance's timer must be retired when the new one commits"
    );

    std::fs::write(
        directory.join("main.js"),
        "import { with_cx } from \"gpui-kit\";\n\
         cx.timer.every(60_000, () => {});\n\
         throw new Error(\"reload failed\");",
    )
    .expect("failing source");
    context
        .update(|window, cx| {
            crate::application::watch::reload(&view, directory, "main.js", window, cx)
        })
        .expect_err("the replacement must fail");
    assert_eq!(
        crate::quickjs::task_count(),
        baseline + 1,
        "work created by a failed reload must be rolled back"
    );

    std::fs::write(
        directory.join("main.js"),
        "import { View } from \"gpui-kit\";\n\
         export default class Broken extends View {\n\
           init(_props, cx) { cx.timer.every(60_000, () => {}); throw new Error(\"init failed\"); }\n\
           render(cx) { return \"unreachable\"; }\n\
         }",
    )
    .expect("initialization-failing source");
    context
        .update(|window, cx| {
            crate::application::watch::reload(&view, directory, "main.js", window, cx)
        })
        .expect_err("initialization failure must roll back the candidate generation");
    assert_eq!(
        crate::quickjs::task_count(),
        baseline + 1,
        "work created by a candidate init must be rolled back without touching the live app"
    );
}
