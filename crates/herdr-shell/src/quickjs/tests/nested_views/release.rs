use super::*;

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
        RootedScriptView(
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
    let mut context = blank_window(cx);
    let tasks_before = runtime.task_count();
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

    assert_eq!(runtime.task_count(), tasks_before + 2);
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
        runtime.task_count(),
        tasks_before + 1,
        "nested cleanup must cancel only the released child's task"
    );

    assert!(context.update(|_, cx| runtime.release_view_handle(second, cx)));
    assert!(runtime.entities().release(application_focus));
    context.update(|_, _| {});
    assert_eq!(runtime.task_count(), tasks_before);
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
    let mut context = blank_window(cx);
    let tasks_before = runtime.task_count();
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

    assert_eq!(runtime.task_count(), tasks_before + 2);
    assert!(context.update(|_, cx| runtime.release_view_handle(parent, cx)));
    assert!(runtime.entities().view(parent).is_none());
    assert!(runtime.entities().view(descendant).is_none());
    assert_eq!(
        runtime.task_count(),
        tasks_before,
        "subtree cleanup must cancel descendant tasks even while GPUI retains their entities"
    );

    drop(retained_descendant);
    drop(parent_entity);
    context.update(|_, _| {});
}
