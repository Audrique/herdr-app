use super::*;
use crate::runtime::scope::ScopePhase;

fn during_call(
    cx: &mut TestAppContext,
    run: impl FnOnce(&Rc<ShellRuntime>, &mut gpui::Window, &mut gpui::App),
) {
    let runtime = isolated_runtime(cx);
    blank_window(cx).update(|window, cx| {
        let (_guard, _) =
            scope::enter_with_runtime(&runtime, window, cx, ScopePhase::Task, None, Rc::default());
        run(&runtime, window, cx);
    });
}

#[test]
fn invalid_arguments_fail_before_scheduling() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    for (call, expected) in [
        ("__sleep(10)", "cx.sleep(ms)"),
        ("__sleep(-1)", "non-negative"),
        ("__timer_after(1e308, () => {})", "duration range"),
        ("__sleep(1.7e22)", "duration range"),
        ("__spawn(async () => {}, {owner:{}})", "opts.owner"),
    ] {
        let error = runtime.with_js(|ctx| ctx.eval::<(), _>(call)).unwrap_err();
        assert!(error.to_string().contains(expected), "{call}: {error}");
    }
    assert_eq!(runtime.task_count(), 0);
}

#[gpui::test]
fn spawn_runs_immediately_and_settles_after_either_promise_outcome(cx: &mut TestAppContext) {
    during_call(cx, |runtime, window, cx| {
        for result in ["return 4", "throw new Error('boom')"] {
            let script = format!(
                r#"
                globalThis.ran = false;
                globalThis.handle = __spawn(async () => {{ ran = true; {result}; }});
                ran && !handle.is_done()
            "#
            );
            let pending = runtime.with_js(|ctx| ctx.eval::<bool, _>(script)).unwrap();
            assert!(pending);
            assert_eq!(runtime.task_count(), 1);
            drain_runtime_jobs(runtime, window, cx);
            assert!(
                runtime
                    .with_js(|ctx| ctx.eval::<bool, _>("handle.is_done()"))
                    .unwrap()
            );
            assert_eq!(runtime.task_count(), 0);
        }
    });
}

#[gpui::test]
fn failed_promise_adoption_releases_the_spawn_slot(cx: &mut TestAppContext) {
    during_call(cx, |runtime, _, _| {
        let error = runtime
            .with_js(|ctx| {
                ctx.eval::<(), _>(
                    r#"
            __spawn(() => {
                const promise = Promise.resolve();
                Object.defineProperty(promise, "then", {
                    get() { throw new Error("cannot adopt"); }
                });
                return promise;
            });
        "#,
                )
            })
            .unwrap_err();
        assert!(error.to_string().contains("cannot adopt"), "{error}");
        assert_eq!(runtime.task_count(), 0);
    });
}

#[gpui::test]
fn throws_and_cancellation_leave_a_completed_handle(cx: &mut TestAppContext) {
    during_call(cx, |runtime, window, cx| {
        let done = runtime
            .with_js(|ctx| {
                ctx.eval::<bool, _>(
                    r#"
            const failed = __spawn(() => { throw new Error("boom"); });
            const pending = __spawn(async () => { await Promise.resolve(); });
            const running = !pending.is_done();
            pending.cancel();
            pending.cancel();
            running && pending.is_done() && failed.is_done()
        "#,
                )
            })
            .unwrap();
        assert!(done);
        assert_eq!(runtime.task_count(), 0);
        drain_runtime_jobs(runtime, window, cx);
        assert_eq!(runtime.task_count(), 0);
    });
}

#[gpui::test]
fn cancelling_a_long_timer_drops_the_waiting_future(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    let mut context = blank_window(cx);
    let task = context.update(|window, cx| {
        let (_guard, _) =
            scope::enter_with_runtime(&runtime, window, cx, ScopePhase::Task, None, Rc::default());
        runtime
            .with_js(|ctx| {
                ctx.eval::<(), _>("globalThis.handle = __timer_every(3_600_000, () => {})")
            })
            .unwrap();
        Rc::downgrade(runtime.tasks.active.borrow().values().next().unwrap())
    });
    context.run_until_parked();
    runtime
        .with_js(|ctx| ctx.eval::<(), _>("handle.cancel()"))
        .unwrap();
    context.run_until_parked();
    assert_eq!(runtime.task_count(), 0);
    assert!(
        task.upgrade().is_none(),
        "a cancelled timer still owns its pending wait"
    );
}
