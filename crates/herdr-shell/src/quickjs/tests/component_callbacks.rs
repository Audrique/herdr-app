use crate::quickjs::ShellRuntime;
use crate::quickjs::elements::recording::TemporarySpecArena;
use crate::quickjs::execution::events::SubscriptionHandler;
use crate::runtime::scope::ScopePhase;
use crate::runtime::{ApplicationGeneration, CallbackEntry, scope};
use crate::view::spec::CallbackId;
use crate::{ComponentCallbackArgument, ComponentCallbackValue, ComponentDataValue};
use gpui::Window;
use rquickjs::{Function, Persistent};
use std::cell::Cell;
use std::rc::Rc;

use gpui::{Empty, TestAppContext, VisualTestContext};
use std::ops::Deref;

fn callback(
    runtime: &Rc<ShellRuntime>,
    source: &str,
    application: Option<Rc<ApplicationGeneration>>,
) -> (CallbackId, u64) {
    let value = runtime
        .with_js(|ctx| {
            let function: Function<'_> = ctx.eval(source)?;
            Ok(Persistent::save(ctx, function))
        })
        .unwrap();
    let mut callbacks = runtime.callbacks.borrow_mut();
    let generation = callbacks.begin();
    let id = callbacks.push(CallbackEntry {
        value,
        view: None,
        application,
        registered_in: None,
    });
    callbacks.commit();
    (id, generation)
}

#[gpui::test]
fn component_callback_results_are_closed_and_jobs_are_drained(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let (callback, _) = callback(
        &runtime,
        r#"(kind) => {
            if (kind === "undefined") return undefined;
            if (kind === "null") return null;
            if (kind === "bool") return true;
            if (kind === "number") return 2.5;
            if (kind === "nan") return NaN;
            if (kind === "infinity") return Infinity;
            if (kind === "negative-infinity") return -Infinity;
            if (kind === "function") return () => {};
            if (kind === "element") return { __id: 7 };
            if (kind === "promise") return Promise.resolve("later");
            if (kind === "rejected-promise") return Promise.reject(new Error("later"));
            Promise.resolve().then(() => { globalThis.__componentJobDrained = true; });
            return "queued";
        }"#,
        None,
    );
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let invoke = |kind: &str, context: &mut VisualTestContext| {
        context.update(|window, cx| {
            runtime.dispatch_component_callback_value(
                callback,
                &[ComponentCallbackArgument::String(kind.into())],
                window,
                cx,
            )
        })
    };

    assert_eq!(
        invoke("undefined", &mut context).unwrap(),
        ComponentCallbackValue::Null
    );
    assert_eq!(
        invoke("null", &mut context).unwrap(),
        ComponentCallbackValue::Null
    );
    assert_eq!(
        invoke("bool", &mut context).unwrap(),
        ComponentCallbackValue::Boolean(true)
    );
    assert_eq!(
        invoke("number", &mut context).unwrap(),
        ComponentCallbackValue::Number(2.5)
    );
    for kind in [
        "nan",
        "infinity",
        "negative-infinity",
        "function",
        "element",
        "promise",
        "rejected-promise",
    ] {
        assert!(
            invoke(kind, &mut context)
                .unwrap_err()
                .to_string()
                .contains(
                    "component callbacks may only return null, boolean, finite number, or string"
                )
        );
    }
    assert_eq!(
        invoke("queued", &mut context).unwrap(),
        ComponentCallbackValue::String("queued".into())
    );
    assert!(
        runtime
            .with_js(|ctx| ctx.eval::<bool, _>("globalThis.__componentJobDrained === true"))
            .unwrap()
    );
}

#[gpui::test]
fn component_delegate_data_is_recursive_bounded_and_does_not_drain_jobs(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let (id, _) = callback(
        &runtime,
        r#"() => { Promise.resolve().then(() => globalThis.__delegateJob = true); return {id: "a", cells: [1, true, null]}; }"#,
        None,
    );
    let data_callback = crate::ComponentDataCallback::from_runtime(&runtime, id);
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let value = context
        .update(|window, cx| data_callback.snapshot_with(&[], window, cx))
        .unwrap();
    let crate::ComponentDataValue::Object(fields) = value else {
        panic!("object")
    };
    assert_eq!(fields[0].0, "id");
    assert!(
        !runtime
            .with_js(|ctx| ctx.eval::<bool, _>("globalThis.__delegateJob === true"))
            .unwrap()
    );
    let (leaky, _) = callback(&runtime, "() => { __div(); return {ok: true}; }", None);
    let leaky = crate::ComponentDataCallback::from_runtime(&runtime, leaky);
    let arena_len = runtime.arena.borrow().len();
    for _ in 0..2 {
        context
            .update(|window, cx| leaky.snapshot_with(&[], window, cx))
            .unwrap();
        assert_eq!(runtime.arena.borrow().len(), arena_len);
    }
}

#[gpui::test]
fn component_delegate_element_is_lazy_and_rejects_non_elements(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let (good, _) = callback(&runtime, "(label) => label", None);
    let (bad, _) = callback(&runtime, "() => ({row: 1})", None);
    let good = crate::ComponentElementCallback::from_runtime(&runtime, good);
    let bad = crate::ComponentElementCallback::from_runtime(&runtime, bad);
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    assert!(
        context
            .update(|window, cx| good.build_with(
                &[ComponentCallbackArgument::String("row".into())],
                window,
                cx
            ))
            .unwrap()
            .is_some()
    );
    assert!(
        context
            .update(|window, cx| bad.build_with(&[], window, cx))
            .is_err()
    );
    let row = ComponentDataValue::Object(vec![
        ("label".into(), ComponentDataValue::String("Ada".into())),
        (
            "__proto__".into(),
            ComponentDataValue::String("safe".into()),
        ),
    ]);
    let (row_renderer, _) = callback(
        &runtime,
        "(row) => Object.getPrototypeOf(row) === null && Object.prototype.hasOwnProperty.call(row, '__proto__') && row.__proto__ === 'safe' ? row.label : ({bad: true})",
        None,
    );
    let row_renderer = crate::ComponentElementCallback::from_runtime(&runtime, row_renderer);
    assert!(
        context
            .update(|window, cx| row_renderer.build_data_with(&[row], window, cx))
            .unwrap()
            .is_some()
    );
}

#[gpui::test]
fn inline_element_callbacks_retire_with_their_element(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let (good, _) = callback(
        &runtime,
        r#"() => __gpui.Button.new("child").on_click(() => {})"#,
        None,
    );
    let (bad, _) = callback(
        &runtime,
        r#"() => { __gpui.Button.new("child").on_click(() => {}); throw new Error("failed render"); }"#,
        None,
    );
    let good = crate::ComponentElementCallback::from_runtime(&runtime, good);
    let bad = crate::ComponentElementCallback::from_runtime(&runtime, bad);
    let baseline = runtime.callbacks.borrow().len();
    struct Probe {
        renderer: Option<crate::ComponentElementCallback>,
        failed: bool,
    }
    impl gpui::Render for Probe {
        fn render(
            &mut self,
            window: &mut Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            use gpui::IntoElement as _;
            let Some(renderer) = &self.renderer else {
                return gpui::div().into_any_element();
            };
            match renderer.build_interactive_data_with(&[], window, cx) {
                Ok(Some(element)) => element,
                result => {
                    self.failed = result.is_err();
                    gpui::div().into_any_element()
                }
            }
        }
    }
    let window = cx.add_window(|_, _| Probe {
        renderer: None,
        failed: false,
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let probe = window.root(&mut context).unwrap();
    for _ in 0..8 {
        probe.update(&mut context, |probe, cx| {
            probe.renderer = Some(good.clone());
            cx.notify();
        });
        context.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(runtime.callbacks.borrow().len(), baseline + 1);
        probe.update(&mut context, |probe, cx| {
            probe.renderer = None;
            cx.notify();
        });
        // The previous frame's event table also owns the lease.
        context.update(|window, cx| window.draw(cx).clear(cx));
        context.update(|window, cx| window.draw(cx).clear(cx));
        assert_eq!(runtime.callbacks.borrow().len(), baseline);
        probe.update(&mut context, |probe, cx| {
            probe.renderer = Some(bad.clone());
            cx.notify();
        });
        context.update(|window, cx| window.draw(cx).clear(cx));
        assert!(context.update(|_, cx| probe.read(cx).failed));
        assert_eq!(runtime.callbacks.borrow().len(), baseline);
        assert!(!runtime.interactive_inline_layout.get());
    }
}

#[gpui::test]
fn temporary_delegate_arena_restores_after_panic_and_later_materializes(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let before = runtime.arena.borrow().len();
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        context.update(|window, cx| {
            let (_scope, _) = scope::enter_with_application(
                &runtime,
                window,
                cx,
                ScopePhase::Layout,
                None,
                crate::host::policy::default(),
                None,
            );
            let _temporary = TemporarySpecArena::enter(&runtime);
            runtime
                .with_js(|ctx| {
                    let div: Function = ctx.globals().get("__div")?;
                    div.call::<_, ()>(())
                })
                .unwrap();
            panic!("delegate dispatch scope panic probe");
        })
    }));
    assert!(panic.is_err());
    assert_eq!(scope::current_phase(), None);
    assert_eq!(runtime.arena.borrow().len(), before);
    drop(context);
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let (id, _) = callback(&runtime, "() => 'still works'", None);
    let callback = crate::ComponentElementCallback::from_runtime(&runtime, id);
    assert!(
        context
            .update(|window, cx| callback.build_with(&[], window, cx))
            .unwrap()
            .is_some()
    );
}

#[gpui::test]
fn component_delegate_capabilities_reject_invalid_data_and_stale_lifetimes(
    cx: &mut TestAppContext,
) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let application = ApplicationGeneration::new(991);
    let (invalid, _) = callback(
        &runtime,
        r#"(kind) => {
            if (kind === "promise") return Promise.resolve(1);
            if (kind === "function") return () => {};
            if (kind === "element") return {__id: 7};
            if (kind === "accessor") return Object.defineProperty({}, "value", {get() { globalThis.__delegateAccessorRan = true; throw new Error("getter ran"); }, enumerable: true});
            if (kind === "prototype") return Object.create({inherited: true});
            return Infinity;
        }"#,
        None,
    );
    let invalid = crate::ComponentDataCallback::from_runtime(&runtime, invalid);
    let (stale, generation) = callback(&runtime, "()=>[]", None);
    let stale = crate::ComponentDataCallback::from_runtime(&runtime, stale);
    let (retired, _) = callback(&runtime, "()=>[]", Some(application.clone()));
    let retired = crate::ComponentElementCallback::from_runtime(&runtime, retired);
    let (notify, _) = callback(&runtime, "(cx)=>{ cx.notify(); return []; }", None);
    let notify = crate::ComponentDataCallback::from_runtime(&runtime, notify);
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    for kind in [
        "promise",
        "function",
        "element",
        "accessor",
        "prototype",
        "number",
    ] {
        assert!(
            context
                .update(|window, cx| invalid.snapshot_with(
                    &[ComponentCallbackArgument::String(kind.into())],
                    window,
                    cx
                ))
                .is_err()
        );
    }
    assert!(
        !runtime
            .with_js(|ctx| ctx.eval::<bool, _>("globalThis.__delegateAccessorRan === true"))
            .unwrap(),
        "delegate validation must reject accessors without invoking their getter"
    );
    let notify_error = context
        .update(|window, cx| notify.snapshot_with(&[], window, cx))
        .unwrap_err();
    assert!(
        notify_error.to_string().contains("layout"),
        "{notify_error:#}"
    );
    runtime.callbacks.borrow_mut().retire(generation);
    assert!(
        context
            .update(|window, cx| stale.snapshot_with(&[], window, cx))
            .unwrap_err()
            .to_string()
            .contains("superseded render")
    );
    application.retire();
    let retired_error = match context.update(|window, cx| retired.build_with(&[], window, cx)) {
        Ok(_) => panic!("retired element callback must fail"),
        Err(error) => error,
    };
    assert!(retired_error.to_string().contains("retired application"));
    let snapshot =
        crate::ComponentDelegateSnapshot::new(vec![ComponentDataValue::String("row".into())]);
    assert_eq!(snapshot.len(), 1);
    assert!(snapshot.row(1).is_err());
}

#[gpui::test]
fn rendered_events_expire_with_the_snapshot_but_subscriptions_follow_the_application(
    cx: &mut TestAppContext,
) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let application = ApplicationGeneration::new(700);
    let (id, generation) = callback(
        &runtime,
        r#"(value, cx) => {
        const calls = globalThis.__calls ??= [];
        calls.push(!cx ? "dock" : typeof value === "object" ? "signal" : String(value));
        Promise.resolve().then(() => calls.push("drained"));
      }"#,
        Some(application.clone()),
    );
    let handler = runtime.callbacks.borrow().get(id).unwrap().value;
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    context.update(|window, cx| {
        let owner = {
            let (_guard, _) = scope::enter_with_application(
                &runtime,
                window,
                cx,
                ScopePhase::Event,
                None,
                crate::host::policy::default(),
                Some(application.clone()),
            );
            SubscriptionHandler::capture(handler.clone())
        };
        runtime.dispatch_change(id, true, window, cx);
        runtime.dispatch_step(id, "increment", window, cx);
        runtime.dispatch_signal(id, window, cx);
        runtime.callbacks.borrow_mut().retire(generation);
        runtime.dispatch_change(id, false, window, cx);
        runtime.dispatch_dock_event(&owner, window, cx);
        application.retire();
        runtime.dispatch_dock_event(&owner, window, cx);
    });
    let calls = runtime
        .with_js(|ctx| ctx.eval::<String, _>("globalThis.__calls.join(',')"))
        .unwrap();
    assert_eq!(
        calls,
        "true,drained,increment,drained,signal,drained,dock,drained"
    );
}

#[gpui::test]
fn component_callback_results_obey_snapshot_and_application_lifetimes(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let application = ApplicationGeneration::new(700);
    let (retired_snapshot, generation) = callback(&runtime, "() => null", None);
    let (retired_application, _) = callback(&runtime, "() => null", Some(application.clone()));
    runtime.callbacks.borrow_mut().retire(generation);
    application.retire();
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);

    let snapshot_error = context
        .update(|window, cx| {
            runtime.dispatch_component_callback_value(retired_snapshot, &[], window, cx)
        })
        .unwrap_err();
    assert!(snapshot_error.to_string().contains("superseded render"));
    let application_error = context
        .update(|window, cx| {
            runtime.dispatch_component_callback_value(retired_application, &[], window, cx)
        })
        .unwrap_err();
    assert!(
        application_error
            .to_string()
            .contains("retired application")
    );
}

#[gpui::test]
fn window_effects_are_once_per_event_and_reset_after_errors(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let (reporter_id, _) = callback(
        &runtime,
        "(message) => { globalThis.__effectError = message; }",
        None,
    );
    let reporter =
        crate::components::registry::ComponentCallback::from_runtime(&runtime, reporter_id);
    let effects = reporter.window_effects();
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let runs = Cell::new(0);

    context
        .update(|window, cx| {
            effects.event(window, cx, |event| -> anyhow::Result<()> {
                assert!(
                    event
                        .run_once::<()>("retry", |_, _| anyhow::bail!("retry me"))
                        .is_err()
                );
                assert!(
                    event.run_once("retry", |_, _| Ok(()))?.executed(),
                    "a failed keyed body must remain retryable in the same event"
                );
                assert!(
                    event
                        .run_once("open", |_, _| {
                            runs.set(runs.get() + 1);
                            Ok(())
                        })?
                        .executed()
                );
                assert!(
                    !event
                        .run_once("open", |_, _| {
                            runs.set(runs.get() + 1);
                            Ok(())
                        })?
                        .executed()
                );
                anyhow::bail!("candidate failed")
            })
        })
        .unwrap_err();
    assert_eq!(runs.get(), 1);
    assert_eq!(
        runtime
            .with_js(|ctx| ctx.eval::<String, _>("globalThis.__effectError"))
            .unwrap(),
        "candidate failed"
    );

    context
        .update(|window, cx| {
            effects.event(window, cx, |event| {
                assert!(
                    event
                        .run_once("open", |_, _| {
                            runs.set(runs.get() + 1);
                            Ok(())
                        })?
                        .executed()
                );
                Ok(())
            })
        })
        .unwrap();
    assert_eq!(runs.get(), 2, "a later event may reuse the same key");
}

#[gpui::test]
fn window_effects_reject_reentry_and_stale_generations(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let application = ApplicationGeneration::new(701);
    let (reporter_id, generation) = callback(
        &runtime,
        "(message) => { globalThis.__effectError = message; }",
        Some(application.clone()),
    );
    let effects =
        crate::components::registry::ComponentCallback::from_runtime(&runtime, reporter_id)
            .window_effects();
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);

    let error = context
        .update(|window, cx| {
            effects.event(window, cx, |event| {
                event
                    .run_once("nested", |window, cx| effects.event(window, cx, |_| Ok(())))
                    .map(|_| ())
            })
        })
        .unwrap_err();
    assert!(error.to_string().contains("already running"));

    runtime.callbacks.borrow_mut().retire(generation);
    let error = context
        .update(|window, cx| effects.event(window, cx, |_| Ok(())))
        .unwrap_err();
    assert!(error.to_string().contains("superseded render"));

    let (application_reporter, _) = callback(&runtime, "() => null", Some(application.clone()));
    let application_effects = crate::components::registry::ComponentCallback::from_runtime(
        &runtime,
        application_reporter,
    )
    .window_effects();
    application.retire();
    let error = context
        .update(|window, cx| application_effects.event(window, cx, |_| Ok(())))
        .unwrap_err();
    assert!(error.to_string().contains("retired application"));
}

#[gpui::test]
fn window_effect_panic_resets_the_event_guard(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let (reporter_id, _) = callback(&runtime, "() => null", None);
    let effects =
        crate::components::registry::ComponentCallback::from_runtime(&runtime, reporter_id)
            .window_effects();
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        context.update(|window, cx| effects.event::<()>(window, cx, |_| panic!("effect panic")))
    }));
    assert!(panic.is_err());
    assert!(!effects.is_active());
}

#[gpui::test]
fn window_effects_reject_render_and_allow_nested_distinct_handles(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let (a_id, _) = callback(&runtime, "() => null", None);
    let (b_id, _) = callback(&runtime, "() => null", None);
    let a = crate::components::registry::ComponentCallback::from_runtime(&runtime, a_id)
        .window_effects();
    let b = crate::components::registry::ComponentCallback::from_runtime(&runtime, b_id)
        .window_effects();
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);

    let error = context
        .update(|window, cx| {
            let (_guard, _) = scope::enter_with_application(
                &runtime,
                window,
                cx,
                ScopePhase::Render,
                None,
                crate::host::policy::default(),
                None,
            );
            a.event(window, cx, |_| Ok(()))
        })
        .unwrap_err();
    assert!(error.to_string().contains("during the `render` phase"));

    context
        .update(|window, cx| {
            a.event(window, cx, |event| {
                event
                    .run_once("a", |window, cx| b.event(window, cx, |_| Ok(())))
                    .map(|_| ())
            })
        })
        .unwrap();
}
