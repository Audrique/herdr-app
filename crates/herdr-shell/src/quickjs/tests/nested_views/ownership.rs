use super::*;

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
    let mut context = blank_window(cx);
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
    let mut context = blank_window(cx);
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
    let mut context = blank_window(cx);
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
    runtime.cancel_application_tasks(&application);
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
    let counts = || (runtime_a.task_count(), runtime_b.task_count());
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
    assert_eq!(counts(), (1, 1));
    assert!(context_a.update(|_, cx| runtime_a.release_view_handle(handle_a, cx)));
    assert_eq!(
        counts(),
        (0, 1),
        "releasing one App's colliding EntityId must preserve the other runtime's task"
    );
    assert!(runtime_b.entities().view(handle_b).is_some());

    assert!(context_b.update(|_, cx| runtime_b.release_view_handle(handle_b, cx)));
    assert_eq!(counts(), (0, 0));
    drop(entity_a);
    drop(entity_b);
}
