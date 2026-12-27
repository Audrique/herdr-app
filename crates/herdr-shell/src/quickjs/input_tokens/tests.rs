use super::{check_event_result, data::TextArguments};
use crate::components::input_tokens::Data;
use crate::quickjs::ShellRuntime;
use crate::quickjs::elements::recording::TemporarySpecArena;
use crate::quickjs::execution::callback::{CallbackEntry, SnapshotHandlers, SubscriptionHandler};
use crate::runtime::scope::ScopePhase;
use crate::runtime::{ApplicationGeneration, scope};
use crate::view::spec::CallbackId;
use rquickjs::{Function, Persistent};
use std::rc::Rc;

use gpui::{Empty, TestAppContext, VisualTestContext, Window};
use std::ops::Deref;

fn callback(
    runtime: &Rc<ShellRuntime>,
    source: &str,
    application: Option<Rc<ApplicationGeneration>>,
) -> (CallbackId, SnapshotHandlers) {
    let value = runtime
        .with_js(|ctx| {
            let function: Function<'_> = ctx.eval(source)?;
            Ok(Persistent::save(ctx, function))
        })
        .unwrap();
    let recording = runtime.record_snapshot().unwrap();
    let id = runtime
        .callbacks
        .borrow_mut()
        .push(CallbackEntry {
            value,
            view: None,
            application,
            registered_in: None,
        })
        .unwrap();
    (id, recording.commit())
}

#[test]
fn text_arguments_reject_non_data_without_invoking_getters() {
    let runtime = ShellRuntime::new().unwrap();
    for expression in [
        "Promise.resolve(1)",
        "() => {}",
        "{__id: 7}",
        "{__handle: 1}",
        "Infinity",
        "Object.create({inherited:true})",
        "{get value(){globalThis.getterRan=true; throw new Error('read');}}",
        "Array(17).fill(null).reduce(acc => [acc], 0)",
        "Array(4096).fill(null)",
        "Object.fromEntries(Array.from({length:1025}, (_,i)=>[i,0]))",
        "'x'.repeat(1024 * 1024 + 1)",
    ] {
        let result = runtime.with_js(|ctx| ctx.eval::<TextArguments, _>(format!("[{expression}]")));
        assert!(result.is_err(), "accepted {expression}");
    }
    assert!(
        runtime
            .with_js(|ctx| ctx.eval::<bool, _>("globalThis.getterRan === undefined"))
            .unwrap()
    );
    let data = runtime
        .with_js(|ctx| ctx.eval::<TextArguments, _>("[{text:'ok', tokens: [true, null, 2]}]"))
        .unwrap();
    assert!(matches!(data.0.as_slice(), [Data::Object(fields)] if fields.len() == 2));
}

#[test]
fn token_listeners_may_only_return_finite_scalar_values_or_nothing() {
    let runtime = ShellRuntime::new().unwrap();
    for (valid, express) in [
        (true, &["undefined", "null", "true", "2.5", "'queued'"][..]),
        (
            false,
            &[
                "NaN",
                "Infinity",
                "-Infinity",
                "() => {}",
                "({__id: 7})",
                "Promise.resolve('later')",
            ][..],
        ),
    ] {
        for expression in express {
            let result = runtime.with_js(|ctx| check_event_result(ctx, ctx.eval(*expression)?));
            assert_eq!(result.is_ok(), valid, "{expression}");
        }
    }
}

#[gpui::test]
fn token_layout_is_read_only_and_events_drain_jobs(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new().unwrap();
    let (render, handlers) = callback(
        &runtime,
        r#"(token) => {
        Promise.resolve().then(() => globalThis.renderJob = true);
        if (Object.getPrototypeOf(token) !== null || !Object.hasOwn(token, '__proto__') || token.__proto__ !== 'safe') throw Error('unsafe payload');
        return token.label;
    }"#,
        None,
    );
    let (notify, _notify_handlers) = callback(&runtime, "(_, cx) => cx.notify()", None);
    let (bad, _bad_handlers) = callback(&runtime, "() => ({notAnElement:true})", None);
    let application = ApplicationGeneration::new(700);
    let (event, _event_handlers) = callback(
        &runtime,
        "(value) => { Promise.resolve().then(() => globalThis.tokenEvent = value); }",
        Some(application.clone()),
    );
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let payload = Data::Object(vec![
        ("__proto__".into(), Data::String("safe".into())),
        ("label".into(), Data::String("Ada".into())),
    ]);
    context.update(|window, cx| {
        assert!(
            crate::materialize::render_token(&runtime, render, payload, window, cx)
                .unwrap()
                .is_some()
        );
        assert!(
            runtime
                .with_js(|ctx| ctx.eval::<bool, _>("globalThis.renderJob === undefined"))
                .unwrap()
        );
        let err = crate::materialize::render_token(&runtime, notify, Data::Null, window, cx)
            .err()
            .expect("layout cannot notify");
        assert!(err.to_string().contains("layout"), "{err:#}");
        assert!(crate::materialize::render_token(&runtime, bad, Data::Null, window, cx).is_err());
        runtime.dispatch_token(event, Data::Number(1.), window, cx);
        application.retire();
        runtime.dispatch_token(event, Data::Number(2.), window, cx);
        assert!(
            runtime
                .with_js(|ctx| ctx
                    .eval::<bool, _>("globalThis.renderJob && globalThis.tokenEvent === 1"))
                .unwrap()
        );
        drop(handlers);
        let err = crate::materialize::render_token(&runtime, render, Data::Null, window, cx)
            .err()
            .expect("snapshot retired");
        assert!(err.to_string().contains("superseded render"), "{err:#}");
    });
}

#[gpui::test]
fn inline_element_callbacks_retire_with_their_element(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new().unwrap();
    let (good, _good_handlers) = callback(
        &runtime,
        r#"() => __gpui.Button.new("child").on_click(() => {})"#,
        None,
    );
    let (bad, _bad_handlers) = callback(
        &runtime,
        r#"() => { __gpui.Button.new("child").on_click(() => {}); throw new Error("failed render"); }"#,
        None,
    );
    let (empty, _empty_handlers) = callback(
        &runtime,
        r#"()=>{__gpui.Button.new("child").on_click(()=>{});return null;}"#,
        None,
    );
    let baseline = runtime.callbacks.borrow().len();
    struct Probe {
        runtime: Rc<ShellRuntime>,
        renderer: Option<CallbackId>,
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
            match crate::materialize::render_token(&self.runtime, *renderer, Data::Null, window, cx)
            {
                Ok(Some(element)) => element,
                result => {
                    self.failed = result.is_err();
                    gpui::div().into_any_element()
                }
            }
        }
    }
    let window = cx.add_window(|_, _| Probe {
        runtime: runtime.clone(),
        renderer: None,
        failed: false,
    });
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let probe = window.root(&mut context).unwrap();
    for _ in 0..8 {
        probe.update(&mut context, |probe, cx| {
            probe.renderer = Some(good);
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
        for (renderer, failed) in [(bad, true), (empty, false)] {
            probe.update(&mut context, |probe, cx| {
                probe.renderer = Some(renderer);
                cx.notify();
            });
            context.update(|window, cx| window.draw(cx).clear(cx));
            assert_eq!(context.update(|_, cx| probe.read(cx).failed), failed);
            assert!(!runtime.callbacks.borrow().is_building());
            assert_eq!(runtime.callbacks.borrow().len(), baseline);
            assert!(!runtime.interactive_inline_layout.get());
        }
    }
}

#[gpui::test]
fn token_render_panic_restores_the_interrupted_recording(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new().unwrap();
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
            let temporary = TemporarySpecArena::enter(&runtime);
            let _recording = temporary.record_interactive().unwrap();
            assert!(runtime.interactive_inline_layout.get());
            assert!(runtime.callbacks.borrow().is_building());
            runtime
                .with_js(|ctx| {
                    let div: Function = ctx.globals().get("__div")?;
                    div.call::<_, ()>(())
                })
                .unwrap();
            panic!("token dispatch scope panic probe");
        })
    }));
    assert!(panic.is_err());
    assert!(!runtime.callbacks.borrow().is_building());
    assert!(!runtime.interactive_inline_layout.get());
    assert_eq!(scope::current_phase(), None);
    assert_eq!(runtime.arena.borrow().len(), before);
    drop(context);
    let window = cx.add_window(|_, _| Empty);
    let mut context = VisualTestContext::from_window(*window.deref(), cx);
    let (id, _id_handlers) = callback(&runtime, "() => 'still works'", None);
    assert!(
        context
            .update(|window, cx| crate::materialize::render_token(
                &runtime,
                id,
                Data::Null,
                window,
                cx
            ))
            .unwrap()
            .is_some()
    );
}

#[gpui::test]
fn rendered_events_expire_with_the_snapshot_but_subscriptions_follow_the_application(
    cx: &mut TestAppContext,
) {
    let runtime = ShellRuntime::new().unwrap();
    let application = ApplicationGeneration::new(700);
    let (id, handlers) = callback(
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
        drop(handlers);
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
