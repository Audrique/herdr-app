pub(in crate::quickjs) mod callback;
pub(in crate::quickjs) mod context;
pub(in crate::quickjs) mod errors;
pub(in crate::quickjs) mod events;
pub(in crate::quickjs) mod jit;
pub(in crate::quickjs) mod limits;
pub(in crate::quickjs) mod tasks;
pub(in crate::quickjs) mod values;
use crate::quickjs::ShellRuntime;
use crate::quickjs::execution::errors::{CodeError, describe};
use anyhow::{Result, anyhow};
use rquickjs::{Ctx, Result as JsResult};

impl ShellRuntime {
    pub(in crate::quickjs) fn job_queue_error(&self) -> Option<anyhow::Error> {
        self.terminal_job_error
            .borrow()
            .as_ref()
            .map(|message| anyhow!(message.clone()))
    }

    /// Permanently quarantines a runtime with an opaque unfinished job wave.
    pub(in crate::quickjs) fn fail_job_queue(&self) -> anyhow::Error {
        let message = "the QuickJS job queue exceeded gpui-shell's transactional limit; the \
                       script runtime was disabled so pending work cannot cross view authority"
            .to_owned();
        if self.terminal_job_error.borrow().is_none() {
            *self.terminal_job_error.borrow_mut() = Some(message.clone());
            self.tasks.shutdown();
        }
        anyhow!(message)
    }

    /// Runs `body` inside the JS context, flattening any exception into an
    /// ordinary error carrying the script's message and stack.
    pub(in crate::quickjs) fn with_js<T>(
        &self,
        body: impl FnOnce(&Ctx<'_>) -> JsResult<T>,
    ) -> Result<T> {
        if let Some(error) = self.job_queue_error() {
            return Err(error);
        }
        let pending_checkpoint = self.nested.checkpoint();
        limits::begin_host_execution();
        let result = self.context.with(|ctx| {
            // Restored rather than cleared, because a `with_js` reached from
            // inside a host call is the case this exists for.
            let outer = self.active_context.replace(Some(ctx.as_raw()));
            let produced = match body(&ctx) {
                Ok(value) => Ok(value),
                Err(error) => Err(CodeError::capture(&ctx, error).into()),
            };
            self.active_context.set(outer);
            produced
        });
        match result {
            Ok(value) => Ok(value),
            Err(error) => {
                self.nested.rollback(pending_checkpoint);
                Err(error)
            }
        }
    }

    /// Runs `body` against the context already executing, when one is.
    ///
    /// For a hook base calls on the shell's behalf from inside an operation the
    /// script started: the runtime's lock is already held, so asking
    /// [`Self::with_js`] for it again would panic on a re-entrant borrow.
    /// Outside such a call this is exactly `with_js`.
    ///
    /// It deliberately does not re-enter the sandbox's host-execution guard or
    /// take a pending-operation checkpoint. The call it is nested inside took
    /// both, and they are what that call will unwind to.
    pub(in crate::quickjs) fn with_js_nested<T>(
        &self,
        body: impl FnOnce(&Ctx<'_>) -> JsResult<T>,
    ) -> Result<T> {
        let Some(raw) = self.active_context.get() else {
            return self.with_js(body);
        };
        // Safe under the same condition `Ctx::from_raw` names: the runtime's
        // lock is held for as long as the call that installed this pointer is
        // on the stack, and this borrow does not outlive `body`.
        let ctx = unsafe { Ctx::from_raw(raw) };
        match body(&ctx) {
            Ok(value) => Ok(value),
            Err(error) => Err(anyhow!("{}", describe(&ctx, error))),
        }
    }
}
