use super::{Readiness, Task};
use crate::{
    host::policy::Policy,
    quickjs::{ShellRuntime, execution::errors::describe_rejection},
    runtime::scope::{self, ScopePhase},
    view::ScriptView,
};
use gpui::Entity;
use std::rc::Rc;

const MAX_JOBS_PER_DRAIN: usize = 100_000;
const MAX_TRANSACTIONAL_JOBS: usize = 10_000;

pub(in crate::quickjs) fn drain_runtime_jobs(
    runtime: &Rc<ShellRuntime>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    if runtime.job_queue_error().is_some() {
        return;
    }
    if let Err(error) = runtime.flush_pending_nested_views(window, cx) {
        tracing::error!("error applying a nested view operation: {error}");
        return;
    }
    match drain_batch(runtime, window, cx, MAX_JOBS_PER_DRAIN) {
        Ok(true) => {}
        Ok(false) => tracing::error!(
            "yielding after {MAX_JOBS_PER_DRAIN} promise jobs, remaining jobs run at the next entry point"
        ),
        Err(error) => tracing::error!("{error}"),
    }
}

/// A nested view may not yield unfinished work across an ownership change.
/// QuickJS has no selective removal, so quarantine an unbounded queue.
pub(in crate::quickjs) fn drain_jobs_transactionally(
    runtime: &Rc<ShellRuntime>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) -> anyhow::Result<()> {
    if let Some(error) = runtime.job_queue_error() {
        return Err(error);
    }

    if drain_batch(runtime, window, cx, MAX_TRANSACTIONAL_JOBS)? {
        Ok(())
    } else {
        Err(runtime.fail_job_queue())
    }
}

/// Apply nested view changes outside the context lock, in the job's live scope.
fn drain_batch(
    runtime: &Rc<ShellRuntime>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
    limit: usize,
) -> anyhow::Result<bool> {
    for _ in 0..limit {
        let pending_checkpoint = runtime.nested.checkpoint();
        match runtime.js_runtime.execute_pending_job() {
            Ok(true) => {
                if let Err(error) = runtime.flush_pending_nested_views(window, cx) {
                    if let Some(terminal) = runtime.job_queue_error() {
                        return Err(terminal);
                    }
                    tracing::error!("error applying a nested view operation: {error}");
                }
            }

            Ok(false) => return Ok(true),
            Err(exception) => {
                runtime.nested.rollback(pending_checkpoint);
                let message = exception.0.with(|ctx| {
                    let thrown = ctx.catch();
                    describe_rejection(&ctx, &thrown)
                });
                tracing::error!("error in a promise continuation: {message}");
            }
        }
    }
    Ok(!runtime.js_runtime.is_job_pending())
}

/// Defer render continuations until the snapshot has been published.
pub(in crate::quickjs) fn drain_after_render(
    runtime: &Rc<ShellRuntime>,
    view: Entity<ScriptView>,
    policy: Rc<Policy>,
    window: &mut gpui::Window,
    cx: &mut gpui::App,
) {
    if runtime.job_queue_error().is_some() || !runtime.js_runtime.is_job_pending() {
        return;
    }

    let task = Rc::new(Task::new(
        runtime,
        "deferred render drain",
        Some(view.downgrade()),
        None,
    ));
    task.policy.replace(Some(policy));
    if let Err(error) = task.register() {
        tracing::error!("deferred drain dropped: {error}");
        return;
    }
    let handle = window.window_handle();
    let mut app = cx.to_async();
    cx.foreground_executor()
        .spawn(async move {
            let entered = handle.update(&mut app, |_, window, cx| {
                let Some(runtime) = task.runtime.upgrade() else {
                    tracing::debug!("deferred drain dropped: the shell runtime has shut down");
                    return;
                };
                let Readiness::Ready(Some(view)) = task.readiness() else {
                    tracing::debug!("deferred drain dropped: its owner or policy was cancelled");
                    return;
                };
                let (guard, _) = scope::enter_with_runtime(
                    &runtime,
                    window,
                    cx,
                    ScopePhase::Task,
                    Some(view),
                    task.policy(),
                );
                drain_runtime_jobs(&runtime, window, cx);
                drop(guard);
            });

            if let Err(error) = entered {
                tracing::debug!("deferred drain dropped: {error}");
            }
            task.finish();
        })
        .detach();
}
