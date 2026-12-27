use crate::host::policy::Policy;
use crate::tests::window::{BlankWindow, blank_window, draw_view, isolated_runtime, snapshot_text};
use crate::{ScriptView, ShellRuntime};
use gpui::{AppContext as _, TestAppContext, VisualTestContext};
use std::ops::Deref;
use std::rc::Rc;

/// Work starts where the context is, which is `init`.
///
/// A module's top level has no `cx` and no way to get one, and that is the
/// point rather than a gap: GPUI has no module top level either, and work there
/// would belong to no view — nothing would own it, and nothing would cancel it.
#[gpui::test]
fn work_starts_from_init_where_the_context_is(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let temp = crate::tests::TempTree::new("top-level");
    let directory = temp.path();
    std::fs::write(
        directory.join("main.js"),
        r#"
import { View } from "gpui-kit";

export default class Panel extends View {
  init(_props, cx) {
    this.task = cx.spawn(async () => {});
  }
  render() {
    return "started";
  }
}
"#,
    )
    .expect("main.js");

    let before = crate::quickjs::task_count();
    let mut context = blank_window(cx);
    context.update(|window, cx| {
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

    assert_eq!(
        crate::quickjs::task_count(),
        before + 1,
        "work started from init must reach the scheduler"
    );
}

/// The claim the async `cx` exists to make: the context a task body was handed
/// still works after an `await`.
///
/// It used to name the call that *started* the task, and that call had returned
/// by the time the continuation ran — so every resumed line had to reach for
/// `with_cx` to get a usable one. The context now names no frame, so there is
/// nothing to go stale.
#[gpui::test]
fn a_task_context_still_works_after_an_await(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let view_type = runtime
        .load_source(
            "async-context.js",
            r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Panel extends View {
  init(_props, cx) {
    this.label = "waiting";
    cx.spawn(async (cx) => {
      await cx.sleep(1);
      // Both of these are the `cx` this body was handed, used well after the
      // call that handed it over returned.
      this.label = `resumed during ${cx.phase()}`;
      cx.notify();
    });
  }
  render(cx) {
    return v_flex().child(this.label);
  }
}
"#,
        )
        .expect("load");

    let mut context = blank_window(cx);
    // `instantiate_view` rather than `instantiate`: the latter opens its scope
    // with no view attached, so a task started from `init` has no owner and its
    // `cx.notify()` reaches nothing.
    let view = context.update(|window, cx| {
        runtime
            .instantiate_view(&view_type, window, cx)
            .expect("instantiate")
    });

    draw_view(&mut context, &view);
    context
        .executor()
        .advance_clock(std::time::Duration::from_millis(5));
    context.run_until_parked();
    draw_view(&mut context, &view);

    let tree = snapshot_text(&mut context, &view);
    assert!(
        tree.contains("resumed during task"),
        "a task context must survive its await and report the live phase: {tree}"
    );
}

/// A granted `process.exit` reaches the host, with the code the script asked
/// for.
///
/// The request used to be written into a cell no production code read: the
/// script got a success and the window stayed open. So the test is not "the
/// flag was set" but "the host was told", which is the only version of this
/// that can go wrong quietly.
#[gpui::test]
fn a_granted_exit_reaches_the_host(cx: &mut TestAppContext) {
    cx.update(crate::init);
    crate::set_capabilities(crate::Capabilities::new().exit(true));

    let asked: std::rc::Rc<std::cell::Cell<Option<i32>>> = Default::default();
    let recorded = asked.clone();
    crate::on_exit_request(move |request, _, _| recorded.set(Some(request.code())));

    let runtime = ShellRuntime::new_isolated().expect("runtime");
    cx.update(|cx| runtime.set_global(cx));

    let source = r#"
import { div, View } from "gpui-kit";
import { v_flex } from "gpui-base";

export default class Quitter extends View {
  init() {
    process.exit(7);
  }

  render(cx) {
    return v_flex().child("still here");
  }
}
"#;
    let view_type = runtime.load_source("quitter.js", source).expect("load");

    let mut context = blank_window(cx);
    context
        .update(|window, cx| runtime.instantiate(&view_type, window, cx))
        .expect("instantiate");

    assert_eq!(
        asked.get(),
        Some(7),
        "the host was never told the script asked to exit"
    );

    crate::clear_exit_handler();
}

/// A watcher does not keep its view alive, and stops when the view goes.
///
/// The loop polls every quarter second for the life of the window. Holding the
/// view strongly would mean a panel removed from a dock is never dropped — the
/// runtime it points at is never dropped either — and the poller goes on stating
/// a directory for a panel nobody can see. Mount and unmount a few and they
/// accumulate.
#[gpui::test]
fn a_watcher_releases_its_view(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);

    let temp = crate::tests::TempTree::new("release");
    let directory = temp.path();
    std::fs::write(
        directory.join("main.js"),
        "import { View } from \"gpui-kit\";\n\
         import { v_flex } from \"gpui-base\";\n\
         export default class Panel extends View { render(cx) { return v_flex(); } }\n",
    )
    .expect("writing main.js");

    let view_type = runtime.load_app(directory, "main.js").expect("load");
    let window = cx.add_window(|_, _| BlankWindow);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);

    let weak = context.update(|window, cx| {
        let object = runtime
            .instantiate(&view_type, window, cx)
            .expect("instantiate");
        let view = cx.new(|_| ScriptView::new(runtime.clone(), object));
        let watch = crate::application::watch::Watcher::start(
            &view,
            directory.to_owned(),
            "main.js",
            window,
            cx,
        )
        .expect("watch");
        watch.forget();
        view.downgrade()
    });

    // Nothing else is holding it: the panel it stood for has been removed.
    context
        .executor()
        .advance_clock(crate::application::watch::POLL_INTERVAL * 2);
    context.run_until_parked();

    assert!(
        weak.upgrade().is_none(),
        "the watcher is still holding the view it was watching for"
    );
}
