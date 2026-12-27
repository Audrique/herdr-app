use super::*;
use crate::host::capability::Capabilities;
use crate::quickjs::ViewObject;
use gpui::AppContext as _;
use rquickjs::Object;

fn start(task: Task) -> Rc<Task> {
    let task = Rc::new(task);
    task.register().unwrap();
    task
}

#[test]
fn cancellation_hooks_can_cancel_related_tasks() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let other = start(Task::new(&runtime, "other", None, None));
    let owner = start(Task::new(&runtime, "owner", None, None));
    let related = other.clone();
    owner
        .cancellation
        .replace(Some(Box::new(move || related.cancel())));
    runtime.tasks.cancel_where(|task| task.id == owner.id);
    assert_eq!(runtime.task_count(), 0);
    assert!(matches!(other.readiness(), Readiness::Cancelled));
}

#[test]
fn finishing_without_resuming_drops_both_promise_handles() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    runtime.context.with(|ctx| {
        let (_, resolve, reject) = ctx.promise().unwrap();
        let task = start(Task::new(
            &runtime,
            "test",
            None,
            Some(Persistent::save(&ctx, resolve)),
        ));
        task.rejection.replace(Some(Persistent::save(&ctx, reject)));
        task.finish();
        assert_eq!(runtime.task_count(), 0);
        assert!(task.take_callback().is_none());
        assert!(task.take_rejection().is_none());
    });
}

#[test]
fn retiring_a_generation_reports_only_its_pending_callbacks() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    runtime.context.with(|ctx| {
        let generation = ApplicationGeneration::new(1);
        let spawn = |api, callback| {
            let mut task = Task::new(&runtime, api, None, callback);
            task.application = Some(generation.clone());
            start(task)
        };
        let timer = || {
            let (_, resolve, _) = ctx.promise().unwrap();
            spawn("timer", Some(Persistent::save(&ctx, resolve)))
        };
        timer().finish();
        let tasks = [timer(), timer(), spawn("idle", None)];
        assert_eq!(
            runtime.cancel_application_tasks(&generation),
            BTreeMap::from([("timer", 2)])
        );
        for task in tasks {
            assert!(task.is_done());
            assert!(task.take_callback().is_none());
        }
        assert!(runtime.cancel_application_tasks(&generation).is_empty());
    });
}

#[test]
fn rollback_and_shutdown_are_local_to_each_runtime() {
    let first = ShellRuntime::new_isolated().unwrap();
    let second = ShellRuntime::new_isolated().unwrap();
    let original = start(Task::new(&first, "original", None, None));
    let outer = first.tasks.checkpoint();
    let parent = start(Task::new(&first, "parent", None, None));
    let inner = first.tasks.checkpoint();
    let child = start(Task::new(&first, "child", None, None));
    let other = start(Task::new(&second, "other", None, None));
    first.tasks.rollback(inner);
    assert!(child.is_done() && !parent.is_done());
    first.tasks.rollback(outer);
    assert!(parent.is_done() && !original.is_done());
    drop(first);
    assert!(original.is_done() && !other.is_done());
    assert_eq!(second.task_count(), 1);
}

#[test]
fn reload_ownership_follows_generation_and_policy_not_task_order() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let policy = Rc::new(Policy::default());
    let old = ApplicationGeneration::new(1);
    let replacement = ApplicationGeneration::new(2);
    let spawn = |policy, application| {
        let mut task = Task::new(&runtime, "test", None, None);
        task.application = Some(application);
        task.policy.replace(Some(policy));
        start(task)
    };
    let new_task = spawn(policy.clone(), replacement);
    let late_old_task = spawn(policy.clone(), old.clone());
    let unrelated = spawn(Rc::default(), ApplicationGeneration::new(3));
    runtime.cancel_application_tasks(&old);
    assert!(late_old_task.is_done() && !new_task.is_done());
    runtime.cancel_policy_tasks(&policy);
    assert!(new_task.is_done() && !unrelated.is_done());
}

fn test_object(runtime: &ShellRuntime) -> ViewObject {
    runtime.context.with(|ctx| {
        ViewObject::unscoped(Persistent::save(
            &ctx,
            Object::new(ctx.clone()).expect("object"),
        ))
    })
}

#[gpui::test]
fn cancelling_a_policy_drops_its_queued_render_drain(cx: &mut TestAppContext) {
    let runtime = isolated_runtime(cx);
    runtime
        .with_js(|ctx| {
            ctx.globals().set("deferred_drain_ran", false)?;
            ctx.eval::<(), _>(
                "Promise.resolve().then(() => { globalThis.deferred_drain_ran = true; });",
            )
        })
        .expect("queue promise job");
    assert!(runtime.js_runtime.is_job_pending());

    let object = test_object(&runtime);
    let mut context = blank_window(cx);
    let view = context.update(|_, cx| cx.new(|_| ScriptView::new(runtime.clone(), object)));
    let weak_view = view.downgrade();
    let policy = Rc::new(Policy::default());

    context.update(|window, cx| {
        drain_after_render(&runtime, view.clone(), policy.clone(), window, cx)
    });
    runtime.cancel_policy_tasks(&policy);
    drop(view);
    context.update(|_, _| {});

    assert_eq!(
        Rc::strong_count(&policy),
        1,
        "a cancelled render drain retained the unloaded plugin policy"
    );
    assert!(
        weak_view.upgrade().is_none(),
        "a queued render drain retained the unloaded plugin view"
    );
    context.run_until_parked();
    let ran = runtime
        .with_js(|ctx| ctx.globals().get::<_, bool>("deferred_drain_ran"))
        .expect("read marker");
    assert!(!ran, "a cancelled policy resumed its queued promise job");
}

#[gpui::test]
fn a_task_whose_owner_is_gone_is_skipped(cx: &mut TestAppContext) {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let object = test_object(&runtime);
    let view = cx.update(|cx| cx.new(|_| ScriptView::new(runtime.clone(), object)));
    let task = start(Task::new(&runtime, "test", Some(view.downgrade()), None));
    assert!(matches!(task.readiness(), Readiness::Ready(Some(_))));

    drop(view);
    cx.update(|_| {});

    assert!(matches!(task.readiness(), Readiness::OwnerGone));
    task.finish();
}

#[test]
fn a_task_keeps_its_creation_policy_without_a_view() {
    let runtime = ShellRuntime::new_isolated().unwrap();
    let plugin = crate::Policy::new()
        .with_capabilities(Capabilities::new().read_roots([std::path::PathBuf::from("/tmp/p")]));
    let task = {
        let _scope = crate::host::policy::test_scope(plugin);
        Task::new(&runtime, "test", None, None)
    };
    assert!(task.policy().capabilities().has_read_access());
    assert!(
        !crate::host::policy::default()
            .capabilities()
            .has_read_access()
    );
}
