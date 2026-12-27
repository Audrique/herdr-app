use super::*;

#[gpui::test]
fn nested_init_receives_props_after_the_final_entity_exists(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let view_type = child_type(
        &runtime,
        r#"
import { div, View } from "gpui-kit";
import { InputState } from "gpui-base";

export default class Child extends View {
  init(props, cx) {
    this.label = props.label;
    this.tick = cx.timer.every(60_000, () => {});
    Promise.resolve().then(() => {
      this.continuation_input = InputState.new({ value: "continued" });
      this.continued = true;
    });
  }
  render(cx) { return this.label; }
}
"#,
    );
    let props = runtime
        .with_js(|ctx| {
            let props = Object::new(ctx.clone())?;
            props.set("label", "from props")?;
            Ok(Persistent::save(ctx, props.into_value()))
        })
        .expect("props");
    let mut context = blank_window(cx);
    let tasks_before = runtime.task_count();
    let records_before = runtime.entities().len();

    let handle = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(
                &view_type,
                crate::host::policy::default(),
                Some(props),
                window,
                cx,
            )
        })
        .expect("instantiate nested child");

    let view = runtime
        .entities()
        .view(handle)
        .expect("the returned handle retains the child entity");
    assert!(
        runtime.entities().focus(handle).is_none(),
        "a view handle must never resolve as another retained type"
    );
    let object = context.update(|_, cx| view.read(cx).object().clone());
    let label = runtime
        .with_js(|ctx| object.clone().restore(ctx)?.get::<_, String>("label"))
        .expect("read initialized label");
    assert_eq!(label, "from props");
    let continued = runtime
        .with_js(|ctx| object.clone().restore(ctx)?.get::<_, bool>("continued"))
        .expect("read init continuation marker");
    assert!(
        continued,
        "successful init promise jobs must drain before the child scope exits"
    );
    assert_eq!(
        runtime.entities().len(),
        records_before + 2,
        "the continuation's retained state must be owned beside its child view"
    );
    assert_eq!(
        runtime.task_count(),
        tasks_before + 1,
        "init work must be registered under the final child owner"
    );

    assert!(context.update(|_, cx| runtime.release_view_handle(handle, cx)));
    assert_eq!(
        runtime.task_count(),
        tasks_before,
        "releasing the handle must cancel its exact-owner task even while a frame retains the entity"
    );
    assert_eq!(runtime.entities().len(), records_before);
    drop(view);
    context.update(|_, _| {});
}

#[gpui::test]
fn successful_child_init_does_not_claim_a_preexisting_parent_job(cx: &mut TestAppContext) {
    check_parent_job(cx, false);
}

#[gpui::test]
fn throwing_child_init_rolls_back_its_job_but_not_a_preexisting_parent_job(
    cx: &mut TestAppContext,
) {
    check_parent_job(cx, true);
}

fn check_parent_job(cx: &mut TestAppContext, fail: bool) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let parent_type = child_type(
        &runtime,
        r#"
import { View } from "gpui-kit";
import { InputState } from "gpui-base";
globalThis.parent_continuations = 0;
globalThis.queue_parent_job = (cx) => Promise.resolve().then(() => {
  globalThis.parent_continuations += 1;
  globalThis.parent_input = InputState.new({ value: "parent" });
  globalThis.parent_tick = cx.timer.every(60_000, () => {});
});
export default class Parent extends View {
  render() { return "parent"; }
}
"#,
    );
    let child_type = child_type(
        &runtime,
        r#"
import { View } from "gpui-kit";
import { InputState } from "gpui-base";
globalThis.child_continuations = 0;
export default class Child extends View {
  init(fail, cx) {
    Promise.resolve().then(() => {
      globalThis.child_continuations += 1;
      this.input = InputState.new({ value: "child" });
      this.tick = cx.timer.every(60_000, () => {});
    });
    if (fail) throw new Error("mixed init failed");
  }
  render() { return "child"; }
}
"#,
    );
    let application = parent_type.application.clone();
    let mut context = blank_window(cx);
    let records_before = runtime.entities().len();
    let tasks_before = runtime.task_count();
    let parent = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(
                &parent_type,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect("parent");
    let parent_entity = runtime.entities().view(parent).expect("parent entity");
    let flags = runtime
        .with_js(|ctx| {
            Ok(Persistent::save(
                ctx,
                rquickjs::Value::new_bool(ctx.clone(), fail),
            ))
        })
        .unwrap();
    let child = context.update(|window, cx| {
        let (_scope, _) = scope::enter_with_application(
            &runtime,
            window,
            cx,
            ScopePhase::Event,
            Some(parent_entity.clone()),
            crate::host::policy::default(),
            application.clone(),
        );
        runtime
            .with_js(|ctx| {
                ctx.globals()
                    .get::<_, Function>("queue_parent_job")?
                    .call::<_, ()>((context_object(ctx, ContextBinding::Ambient)?,))
            })
            .expect("queue parent continuation");
        runtime.instantiate_nested_view(
            &child_type,
            crate::host::policy::default(),
            Some(flags),
            window,
            cx,
        )
    });
    for counter in ["parent_continuations", "child_continuations"] {
        let count = runtime
            .with_js(|ctx| ctx.globals().get::<_, usize>(counter))
            .unwrap();
        assert_eq!(count, 1, "{counter}");
    }
    if fail {
        let error = child.expect_err("child init must fail");
        assert!(error.to_string().contains("mixed init failed"), "{error}");
    } else {
        let child = child.expect("child");
        assert_eq!(runtime.entities().len(), records_before + 4);
        assert_eq!(runtime.task_count(), tasks_before + 2);

        assert!(context.update(|_, cx| runtime.release_view_handle(child, cx)));
    }
    assert_eq!(
        runtime.entities().len(),
        records_before + 2,
        "the parent view and its continuation-owned input survive"
    );
    assert_eq!(
        runtime.task_count(),
        tasks_before + 1,
        "the parent continuation-owned timer survives"
    );

    assert!(context.update(|_, cx| runtime.release_view_handle(parent, cx)));
    assert_eq!(runtime.entities().len(), records_before);
    assert_eq!(runtime.task_count(), tasks_before);
    drop(parent_entity);
    context.update(|_, _| {});
}

#[gpui::test]
fn successor_first_init_chain_fails_the_runtime_and_rolls_back_the_child(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let parent_type = child_type(
        &runtime,
        r#"
import { div, View } from "gpui-kit";
export default class Parent extends View {
  render() { return "parent"; }
}
"#,
    );
    let child_type = child_type(
        &runtime,
        r#"
import { div, View } from "gpui-kit";
import { InputState } from "gpui-base";
globalThis.successor_runs = 0;
export default class BrokenChild extends View {
  init(_props, cx) {
    this.input = InputState.new({ value: "candidate" });
    this.tick = cx.timer.every(60_000, () => {});
    const again = () => {
      Promise.resolve().then(again);
      Promise.resolve().then(again);
      globalThis.successor_runs += 1;
    };
    Promise.resolve().then(again);
  }
  render(cx) { return "unreachable"; }
}
"#,
    );
    let mut context = blank_window(cx);
    let parent = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(
                &parent_type,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect("parent");
    let parent_entity = runtime.entities().view(parent).expect("parent entity");
    let records_before = runtime.entities().len();
    let tasks_before = runtime.task_count();

    let error = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(
                &child_type,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect_err("a non-quiescing init wave must fail within the host job bound");

    assert!(error.to_string().contains("job queue"), "{error}");
    assert_eq!(
        runtime.entities().len(),
        records_before,
        "terminal job failure must roll back the candidate child locally"
    );
    assert_eq!(runtime.task_count(), tasks_before);
    context.update(|window, cx| {
        tasks::drain_after_render(
            &runtime,
            parent_entity.clone(),
            crate::host::policy::default(),
            window,
            cx,
        )
    });
    assert_eq!(
        runtime.task_count(),
        tasks_before,
        "terminal pending jobs must not register a later deferred drain"
    );
    let disabled = context.update(|window, cx| {
        runtime.instantiate_nested_view(
            &child_type,
            crate::host::policy::default(),
            None,
            window,
            cx,
        )
    });
    assert!(
        disabled
            .expect_err("the failed runtime must refuse later script execution")
            .to_string()
            .contains("job queue")
    );
    assert!(context.update(|_, cx| runtime.release_view_handle(parent, cx)));
    drop(parent_entity);
}

#[gpui::test]
fn failed_child_init_rolls_back_only_the_candidate_child(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let view_type = child_type(
        &runtime,
        r#"
import { div, View } from "gpui-kit";
import { InputState } from "gpui-base";
globalThis.failed_child_continuations = 0;

export default class BrokenChild extends View {
  init(props, cx) {
    this.input = InputState.new({ value: props.value });
    this.tick = cx.timer.every(60_000, () => {});
    Promise.resolve().then(() => {
      globalThis.failed_child_continuations += 1;
      globalThis.continuation_input = InputState.new({ value: "continued" });
    });
    throw new Error("child init failed");
  }
  render(cx) { return "unreachable"; }
}
"#,
    );
    let application = view_type.application.clone().expect("application");
    let props = runtime
        .with_js(|ctx| {
            let props = Object::new(ctx.clone())?;
            props.set("value", "candidate")?;
            Ok(Persistent::save(ctx, props.into_value()))
        })
        .expect("props");
    let mut context = blank_window(cx);
    let application_focus = context
        .update(|_, cx| runtime.entities().create_focus(Some(application), cx))
        .expect("room for one focus handle");
    let records_before = runtime.entities().len();
    let tasks_before = runtime.task_count();

    let error = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(
                &view_type,
                crate::host::policy::default(),
                Some(props),
                window,
                cx,
            )
        })
        .expect_err("child init must fail");

    assert!(error.to_string().contains("child init failed"), "{error}");
    assert_eq!(
        runtime.entities().len(),
        records_before,
        "the child handle and retained state created by init must roll back"
    );
    assert!(
        runtime.entities().focus(application_focus).is_some(),
        "rollback must preserve application-owned state"
    );
    assert_eq!(
        runtime.task_count(),
        tasks_before,
        "rollback must cancel the candidate child's exact-owner task"
    );
    let continuations = runtime
        .with_js(|ctx| ctx.globals().get::<_, usize>("failed_child_continuations"))
        .expect("continuation count");
    assert_eq!(
        continuations, 1,
        "init promise jobs must drain while the candidate child still owns the scope"
    );

    context.update(|window, cx| tasks::drain_runtime_jobs(&runtime, window, cx));
    assert_eq!(runtime.entities().len(), records_before);

    assert!(runtime.entities().release(application_focus));
}
