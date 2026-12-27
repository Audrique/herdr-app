use crate::quickjs::cancel_application_tasks;

use crate::host::policy::Policy;
use crate::quickjs::execution::context::{ContextBinding, context_object};
use crate::quickjs::execution::tasks;
use crate::quickjs::execution::tasks::task_count;
use crate::quickjs::views::nested::Mutation;
use crate::quickjs::{ShellRuntime, ViewType};
use crate::runtime::scope::ScopePhase;
use crate::runtime::{ApplicationGeneration, scope};
use crate::view::ScriptView;
use gpui::{Entity, Window};
use rquickjs::Function;
use std::cell::Cell;
use std::rc::Rc;

use gpui::{ClickEvent, TestAppContext, VisualTestContext};
use rquickjs::{Object, Persistent};

struct ChildMount(Entity<ScriptView>);

impl gpui::Render for ChildMount {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        self.0.clone()
    }
}

fn child_type(runtime: &Rc<ShellRuntime>, source: &str) -> ViewType {
    let mut view_type = runtime
        .load_source("nested-child.js", source)
        .expect("load child view");
    view_type.application = Some(ApplicationGeneration::new(7));
    view_type
}

#[gpui::test]
fn foreign_release_cannot_probe_or_remove_a_dead_nested_alias(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let owner_application = ApplicationGeneration::new(71);
    let foreign_application = ApplicationGeneration::new(72);
    let owner_policy = Rc::new(Policy::default());
    let foreign_policy = Rc::new(Policy::default());
    let mut view_type = child_type(
        &runtime,
        r#"
import { div, View } from "gpui-kit";
export default class Child extends View { render(cx) { return "child"; } }
"#,
    );
    view_type.application = Some(owner_application.clone());
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let handle = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(&view_type, owner_policy.clone(), None, window, cx)
        })
        .expect("child");
    let token = 91;
    runtime.nested.register_for_test(
        token,
        handle,
        owner_policy.clone(),
        owner_application.clone(),
    );
    let release = runtime
        .entities()
        .release_view(handle)
        .expect("typed child release");
    context.update(|_, cx| release.retire(cx));
    assert!(runtime.entities().view(handle).is_none());

    let foreign = context.update(|window, cx| {
        let (_scope, _) = scope::enter_with_application(
            &runtime,
            window,
            cx,
            ScopePhase::Event,
            None,
            foreign_policy,
            Some(foreign_application),
        );
        runtime.with_js(|ctx| runtime.queue_nested_mutation(ctx, token, Mutation::Release))
    });
    assert!(foreign.is_err(), "foreign authority must be rejected");
    assert!(
        runtime.nested.contains(token),
        "foreign release observed liveness and removed the dead alias"
    );

    let owner = context.update(|window, cx| {
        let (_scope, _) = scope::enter_with_application(
            &runtime,
            window,
            cx,
            ScopePhase::Event,
            None,
            owner_policy,
            Some(owner_application),
        );
        runtime.with_js(|ctx| runtime.queue_nested_mutation(ctx, token, Mutation::Release))
    });
    assert!(!owner.expect("owner call"));
    assert!(!runtime.nested.contains(token));
}

#[gpui::test]
fn targeted_notify_rejects_an_entity_from_another_application(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let owner_application = ApplicationGeneration::new(81);
    let foreign_application = ApplicationGeneration::new(82);
    let owner_policy = Rc::new(Policy::default());
    let foreign_policy = Rc::new(Policy::default());
    let mut view_type = child_type(
        &runtime,
        r#"
import { View } from "gpui-kit";
export default class Child extends View { render(cx) { return "child"; } }
"#,
    );
    view_type.application = Some(owner_application.clone());
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let handle = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(&view_type, owner_policy.clone(), None, window, cx)
        })
        .expect("child");
    let token = 92;
    runtime.nested.register_for_test(
        token,
        handle,
        owner_policy.clone(),
        owner_application.clone(),
    );

    let foreign = context.update(|window, cx| {
        let (_scope, _) = scope::enter_with_application(
            &runtime,
            window,
            cx,
            ScopePhase::Event,
            None,
            foreign_policy,
            Some(foreign_application),
        );
        runtime.with_js(|ctx| runtime.queue_nested_mutation(ctx, token, Mutation::Notify))
    });
    assert!(foreign.is_err(), "foreign application must be rejected");
    assert!(
        runtime.nested.contains(token),
        "a foreign notify must not invalidate the owner's alias"
    );

    let owner = context.update(|window, cx| {
        let (_scope, _) = scope::enter_with_application(
            &runtime,
            window,
            cx,
            ScopePhase::Event,
            None,
            owner_policy,
            Some(owner_application),
        );
        runtime.with_js(|ctx| runtime.queue_nested_mutation(ctx, token, Mutation::Notify))
    });
    owner.expect("owner application can notify its live child");
}

#[gpui::test]
fn releasing_a_rendered_child_retires_callbacks_while_a_frame_retains_it(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let view_type = child_type(
        &runtime,
        r#"
import { View, div } from "gpui-kit";
globalThis.child_hits = 0;

export default class Child extends View {
  render(cx) {
    return div()
      .on_click(() => { globalThis.child_hits += 1; })
      .child("child");
  }
}
"#,
    );
    let runtime_for_window = runtime.clone();
    let handle_slot = Rc::new(Cell::new(None));
    let handle_for_window = handle_slot.clone();
    let window = cx.add_window(move |window, cx| {
        let handle = runtime_for_window
            .instantiate_nested_view(&view_type, crate::host::policy::default(), None, window, cx)
            .expect("child");
        handle_for_window.set(Some(handle));
        ChildMount(
            runtime_for_window
                .entities()
                .view(handle)
                .expect("retained child"),
        )
    });
    let mut context = VisualTestContext::from_window(*window, cx);
    context.update(|window, cx| window.draw(cx).clear(cx));

    let handle = handle_slot.get().expect("child handle");
    let retained_frame = runtime.entities().view(handle).expect("frame entity clone");
    let callback = runtime
        .live_callback_ids()
        .into_iter()
        .next()
        .expect("rendered click callback");
    assert_eq!(runtime.live_callbacks(), 1);

    assert!(context.update(|_, cx| runtime.release_view_handle(handle, cx)));
    assert_eq!(
        runtime.live_callbacks(),
        0,
        "release must retire current and previous callback generations immediately"
    );
    context
        .update(|window, cx| runtime.dispatch_click(callback, &ClickEvent::default(), window, cx));
    let hits = runtime
        .with_js(|ctx| ctx.globals().get::<_, usize>("child_hits"))
        .expect("child hit count");
    assert_eq!(hits, 0, "a released callback must be inert");
    assert!(runtime.entities().view(handle).is_none());
    assert!(
        !context.update(|_, cx| runtime.release_view_handle(handle, cx)),
        "typed release must reject a stale view handle"
    );

    drop(retained_frame);
    context.update(|window, _| window.remove_window());
    context.run_until_parked();
    drop(context);
    let weak_runtime = Rc::downgrade(&runtime);
    drop(runtime);
    assert!(
        weak_runtime.upgrade().is_none(),
        "retired callbacks must not keep the child and runtime in a cycle"
    );
}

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
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let tasks_before = task_count();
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
        task_count(),
        tasks_before + 1,
        "init work must be registered under the final child owner"
    );

    assert!(context.update(|_, cx| runtime.release_view_handle(handle, cx)));
    assert_eq!(
        task_count(),
        tasks_before,
        "releasing the handle must cancel its exact-owner task even while a frame retains the entity"
    );
    assert_eq!(runtime.entities().len(), records_before);
    drop(view);
    context.update(|_, _| {});
}

#[gpui::test]
fn successful_child_init_does_not_claim_a_preexisting_parent_job(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let parent_type = child_type(
        &runtime,
        r#"
import { div, View } from "gpui-kit";
import { InputState } from "gpui-base";
globalThis.parent_continuations = 0;
// Takes a context, because module scope has none: the caller is a live host
// call and hands one in, and the async flavour is still usable when the drain
// runs this `.then` later.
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
import { div, View } from "gpui-kit";
import { InputState } from "gpui-base";
globalThis.child_continuations = 0;
export default class Child extends View {
  init(_props, cx) {
    Promise.resolve().then(() => {
      globalThis.child_continuations += 1;
      this.input = InputState.new({ value: "child" });
      this.tick = cx.timer.every(60_000, () => {});
    });
  }
  render(cx) { return "child"; }
}
"#,
    );
    let application = parent_type.application.clone();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let records_before = runtime.entities().len();
    let tasks_before = task_count();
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
    let child = context
        .update(|window, cx| {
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
                None,
                window,
                cx,
            )
        })
        .expect("child");

    assert_eq!(
        runtime
            .with_js(|ctx| ctx.globals().get::<_, usize>("parent_continuations"))
            .expect("parent count"),
        1
    );
    assert_eq!(
        runtime
            .with_js(|ctx| ctx.globals().get::<_, usize>("child_continuations"))
            .expect("child count"),
        1
    );
    assert_eq!(runtime.entities().len(), records_before + 4);
    assert_eq!(task_count(), tasks_before + 2);

    assert!(context.update(|_, cx| runtime.release_view_handle(child, cx)));
    assert_eq!(
        runtime.entities().len(),
        records_before + 2,
        "child release must preserve the parent view and its continuation-owned input"
    );
    assert_eq!(
        task_count(),
        tasks_before + 1,
        "child release must preserve the parent continuation-owned timer"
    );

    assert!(context.update(|_, cx| runtime.release_view_handle(parent, cx)));
    assert_eq!(runtime.entities().len(), records_before);
    assert_eq!(task_count(), tasks_before);
    drop(parent_entity);
    context.update(|_, _| {});
}

#[gpui::test]
fn throwing_child_init_rolls_back_its_job_but_not_a_preexisting_parent_job(
    cx: &mut TestAppContext,
) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let parent_type = child_type(
        &runtime,
        r#"
import { div, View } from "gpui-kit";
import { InputState } from "gpui-base";
globalThis.parent_continuations = 0;
// Takes a context, because module scope has none: the caller is a live host
// call and hands one in, and the async flavour is still usable when the drain
// runs this `.then` later.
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
import { div, View } from "gpui-kit";
import { InputState } from "gpui-base";
globalThis.child_continuations = 0;
export default class BrokenChild extends View {
  init(_props, cx) {
    Promise.resolve().then(() => {
      globalThis.child_continuations += 1;
      this.input = InputState.new({ value: "child" });
      this.tick = cx.timer.every(60_000, () => {});
    });
    throw new Error("mixed init failed");
  }
  render(cx) { return "unreachable"; }
}
"#,
    );
    let application = parent_type.application.clone();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let records_before = runtime.entities().len();
    let tasks_before = task_count();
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
    let error = context
        .update(|window, cx| {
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
                None,
                window,
                cx,
            )
        })
        .expect_err("child init must fail");

    assert!(error.to_string().contains("mixed init failed"), "{error}");
    assert_eq!(
        runtime
            .with_js(|ctx| ctx.globals().get::<_, usize>("parent_continuations"))
            .expect("parent count"),
        1
    );
    assert_eq!(
        runtime
            .with_js(|ctx| ctx.globals().get::<_, usize>("child_continuations"))
            .expect("child count"),
        1
    );
    assert_eq!(
        runtime.entities().len(),
        records_before + 2,
        "failed child rollback must preserve the parent view and continuation-owned input"
    );
    assert_eq!(
        task_count(),
        tasks_before + 1,
        "failed child rollback must preserve the parent continuation-owned timer"
    );

    assert!(context.update(|_, cx| runtime.release_view_handle(parent, cx)));
    assert_eq!(runtime.entities().len(), records_before);
    assert_eq!(task_count(), tasks_before);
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
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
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
    let tasks_before = task_count();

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
    assert_eq!(task_count(), tasks_before);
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
        task_count(),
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
fn nested_view_retains_the_real_loaded_application_lease(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let temp = crate::tests::TempTree::new("nested-view-lease");
    let root = temp.path();
    std::fs::write(
        root.join("main.js"),
        r#"
import { div, View } from "gpui-kit";
export default class Child extends View {
  render(cx) { return "loaded child"; }
}
"#,
    )
    .expect("application source");
    let view_type = runtime.load_app(root, "main.js").expect("loaded app");
    let application = view_type
        .application
        .clone()
        .expect("real application lease");
    assert_eq!(runtime.app_modules.registration_count(), 1);
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let handle = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(
                &view_type,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect("nested loaded child");
    let view = runtime.entities().view(handle).expect("retained child");
    let child_application = context.update(|_, cx| {
        view.read(cx)
            .application_generation()
            .expect("child application")
    });
    assert!(Rc::ptr_eq(&child_application, &application));

    drop(view_type);
    assert_eq!(
        runtime.app_modules.registration_count(),
        1,
        "the retained child object must keep its evaluated module lease"
    );
    context.update(|_, cx| runtime.release_application_generation(&application, cx));
    cancel_application_tasks(&application);
    assert!(
        runtime.entities().view(handle).is_none(),
        "application unload must remove the child's retained handle"
    );
    drop(view);
    drop(child_application);
    drop(application);
    context.update(|_, _| {});
    assert_eq!(
        runtime.app_modules.registration_count(),
        1,
        "the code cache retains the resolver, not the retired incarnation"
    );
}

#[gpui::test]
fn releasing_one_child_preserves_its_sibling_and_application_state(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let view_type = child_type(
        &runtime,
        r#"
import { div, View } from "gpui-kit";
import { InputState } from "gpui-base";

export default class Child extends View {
  init(_props, cx) {
    this.input = InputState.new();
    this.tick = cx.timer.every(60_000, () => {});
  }
  render(cx) { return "child"; }
}
"#,
    );
    let application = view_type.application.clone().expect("application");
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let tasks_before = task_count();
    let application_focus = context
        .update(|_, cx| runtime.entities().create_focus(Some(application), cx))
        .expect("room for one focus handle");
    assert!(
        !context.update(|_, cx| runtime.release_view_handle(application_focus, cx)),
        "typed view release must reject a live handle of another retained type"
    );
    let first = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(
                &view_type,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect("first child");
    let second = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(
                &view_type,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect("second child");

    assert_eq!(task_count(), tasks_before + 2);
    assert!(context.update(|_, cx| runtime.release_view_handle(first, cx)));
    context.update(|_, _| {});

    assert!(runtime.entities().view(first).is_none());
    assert!(
        runtime.entities().view(second).is_some(),
        "releasing one child must preserve its sibling"
    );
    assert!(
        runtime.entities().focus(application_focus).is_some(),
        "nested cleanup must not release application-owned retained state"
    );
    assert_eq!(
        task_count(),
        tasks_before + 1,
        "nested cleanup must cancel only the released child's task"
    );

    assert!(context.update(|_, cx| runtime.release_view_handle(second, cx)));
    assert!(runtime.entities().release(application_focus));
    context.update(|_, _| {});
    assert_eq!(task_count(), tasks_before);
}

#[gpui::test]
fn releasing_a_child_recursively_cancels_retained_descendant_tasks(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().expect("runtime");
    let view_type = child_type(
        &runtime,
        r#"
import { div, View } from "gpui-kit";

export default class Child extends View {
  init(_props, cx) { this.tick = cx.timer.every(60_000, () => {}); }
  render(cx) { return "child"; }
}
"#,
    );
    let application = view_type.application.clone();
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let tasks_before = task_count();
    let parent = context
        .update(|window, cx| {
            runtime.instantiate_nested_view(
                &view_type,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect("parent child");
    let parent_entity = runtime.entities().view(parent).expect("parent entity");
    let descendant = context
        .update(|window, cx| {
            let (_scope, _) = scope::enter_with_application(
                &runtime,
                window,
                cx,
                ScopePhase::Event,
                Some(parent_entity.clone()),
                crate::host::policy::default(),
                application.clone(),
            );
            runtime.instantiate_nested_view(
                &view_type,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect("descendant child");
    let retained_descendant = runtime
        .entities()
        .view(descendant)
        .expect("descendant entity clone");

    assert_eq!(task_count(), tasks_before + 2);
    assert!(context.update(|_, cx| runtime.release_view_handle(parent, cx)));
    assert!(runtime.entities().view(parent).is_none());
    assert!(runtime.entities().view(descendant).is_none());
    assert_eq!(
        task_count(),
        tasks_before,
        "subtree cleanup must cancel descendant tasks even while GPUI retains their entities"
    );

    drop(retained_descendant);
    drop(parent_entity);
    context.update(|_, _| {});
}

#[gpui::test]
fn exact_view_cancellation_is_qualified_by_runtime_across_apps(cx: &mut TestAppContext) {
    let runtime_a = ShellRuntime::new_isolated().expect("first runtime");
    let runtime_b = ShellRuntime::new_isolated().expect("second runtime");
    let view_type_a = child_type(
        &runtime_a,
        r#"
import { div, View } from "gpui-kit";
export default class Child extends View {
  init(_props, cx) { this.tick = cx.timer.every(60_000, () => {}); }
  render() { return "a"; }
}
"#,
    );
    let view_type_b = child_type(
        &runtime_b,
        r#"
import { div, View } from "gpui-kit";
export default class Child extends View {
  init(_props, cx) { this.tick = cx.timer.every(60_000, () => {}); }
  render(cx) { return "b"; }
}
"#,
    );
    let mut other = cx.new_app();
    let window_a = cx.add_window(|_, _| gpui::Empty);
    let window_b = other.add_window(|_, _| gpui::Empty);
    let mut context_a = VisualTestContext::from_window(*window_a, cx);
    let mut context_b = VisualTestContext::from_window(*window_b, &other);
    let tasks_before = task_count();
    let handle_a = context_a
        .update(|window, cx| {
            runtime_a.instantiate_nested_view(
                &view_type_a,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect("first child");
    let handle_b = context_b
        .update(|window, cx| {
            runtime_b.instantiate_nested_view(
                &view_type_b,
                crate::host::policy::default(),
                None,
                window,
                cx,
            )
        })
        .expect("second child");
    let entity_a = runtime_a.entities().view(handle_a).expect("first entity");
    let entity_b = runtime_b.entities().view(handle_b).expect("second entity");

    assert_eq!(
        entity_a.entity_id(),
        entity_b.entity_id(),
        "fresh Apps must reproduce the local EntityId collision exercised by this test"
    );
    assert!(
        !context_b.update(|_, cx| runtime_b.release_view_handle(handle_a, cx)),
        "typed release must reject a handle from another runtime's store"
    );
    assert!(runtime_b.entities().view(handle_b).is_some());
    assert_eq!(task_count(), tasks_before + 2);
    assert!(context_a.update(|_, cx| runtime_a.release_view_handle(handle_a, cx)));
    assert_eq!(
        task_count(),
        tasks_before + 1,
        "releasing one App's colliding EntityId must preserve the other runtime's task"
    );
    assert!(runtime_b.entities().view(handle_b).is_some());

    assert!(context_b.update(|_, cx| runtime_b.release_view_handle(handle_b, cx)));
    assert_eq!(task_count(), tasks_before);
    drop(entity_a);
    drop(entity_b);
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
    let window = cx.add_window(|_, _| gpui::Empty);
    let mut context = VisualTestContext::from_window(*window, cx);
    let application_focus = context
        .update(|_, cx| runtime.entities().create_focus(Some(application), cx))
        .expect("room for one focus handle");
    let records_before = runtime.entities().len();
    let tasks_before = task_count();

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
        task_count(),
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
