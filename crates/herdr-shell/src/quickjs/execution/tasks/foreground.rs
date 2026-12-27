use super::{Task, drain_runtime_jobs};
use crate::{
    runtime::scope::{self, ScopePhase},
    view::ScriptView,
};
use gpui::{AnyWindowHandle, AsyncApp, BackgroundExecutor, Entity, ForegroundExecutor};
use rquickjs::{Ctx, Exception, Result as JsResult};

#[derive(Clone)]
pub(in crate::quickjs) struct Host {
    window: AnyWindowHandle,
    app: AsyncApp,
    pub(super) foreground: ForegroundExecutor,
    pub(super) background: BackgroundExecutor,
}

impl Host {
    pub(in crate::quickjs) fn capture(ctx: &Ctx<'_>, api: &str) -> JsResult<Self> {
        let Some(generation) = scope::current_generation() else {
            return Err(outside_host_call(ctx, api));
        };

        scope::with_context(generation, |window, app| Host {
            window: window.window_handle(),
            app: app.to_async(),
            foreground: app.foreground_executor().clone(),
            background: app.background_executor().clone(),
        })
        .map_err(|error| Exception::throw_type(ctx, &error.to_string()))
    }

    pub(in crate::quickjs) fn run_blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
        done: impl FnOnce(Result<T, String>) + 'static,
    ) {
        let background = self.background.clone();
        self.foreground
            .spawn(async move {
                done(background.spawn(async move { work() }).await);
            })
            .detach();
    }

    pub(super) fn resume(
        &self,
        task: &Task,
        owner: Option<Entity<ScriptView>>,
        body: impl FnOnce(&Ctx<'_>) -> JsResult<()>,
    ) {
        let mut app = self.app.clone();
        let entered = self.window.update(&mut app, |_, window, cx| {
            let Some(runtime) = task.runtime.upgrade() else {
                tracing::debug!("script task dropped: the shell runtime has already shut down");
                return;
            };

            // The resumed call has no enclosing policy. Keep its explicit scope
            // live through the promise jobs the callback enqueues.
            let (_guard, _) = scope::enter_with_application(
                &runtime,
                window,
                cx,
                ScopePhase::Task,
                owner,
                task.policy(),
                task.application.clone(),
            );
            if let Err(error) = runtime.with_js(body) {
                tracing::error!("error in script task: {error}");
            }
            drain_runtime_jobs(&runtime, window, cx);
        });

        if let Err(error) = entered {
            tracing::debug!("script task dropped: {error}");
        }
    }
}

fn outside_host_call(ctx: &Ctx<'_>, api: &str) -> rquickjs::Error {
    Exception::throw_type(
        ctx,
        &format!(
            "{api} was called with no host call in progress. It needs the window and app of \
             a live call, so call it from render, from an event handler, or from a task the \
             scheduler resumed — not from a bare promise callback."
        ),
    )
}
