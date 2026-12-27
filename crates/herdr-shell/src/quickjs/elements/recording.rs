use crate::{
    quickjs::{
        ShellRuntime,
        execution::callback::{CallbackEntry, SnapshotRecording},
    },
    runtime::{scope, scope::ScopePhase},
    view::spec::{CallbackId, SpecArena},
};
use rquickjs::{Ctx, Exception, Function, Persistent, Result as JsResult};
use std::rc::Rc;

/// Nested recordings restore the interrupted render even on a JS exception.
pub(in crate::quickjs) struct TemporarySpecArena<'a> {
    was_interactive: bool,
    runtime: &'a Rc<ShellRuntime>,
    outer: Option<SpecArena>,
}

impl<'a> TemporarySpecArena<'a> {
    pub(in crate::quickjs) fn enter(runtime: &'a Rc<ShellRuntime>) -> Self {
        let outer = std::mem::take(&mut *runtime.arena.borrow_mut());
        Self {
            runtime,
            was_interactive: runtime.interactive_inline_layout.replace(false),
            outer: Some(outer),
        }
    }

    pub(in crate::quickjs) fn record_interactive(&self) -> anyhow::Result<SnapshotRecording<'a>> {
        let recording = self.runtime.record_snapshot()?;
        self.runtime.interactive_inline_layout.set(true);
        Ok(recording)
    }

    pub(in crate::quickjs) fn finish(mut self) -> SpecArena {
        std::mem::replace(
            &mut *self.runtime.arena.borrow_mut(),
            self.outer.take().expect("temporary arena outer"),
        )
    }
}

impl Drop for TemporarySpecArena<'_> {
    fn drop(&mut self) {
        self.runtime
            .interactive_inline_layout
            .set(self.was_interactive);
        if let Some(outer) = self.outer.take() {
            *self.runtime.arena.borrow_mut() = outer;
        }
    }
}

impl ShellRuntime {
    pub(in crate::quickjs) fn record_handler(
        &self,
        ctx: &Ctx<'_>,
        method: &str,
        handler: Persistent<Function<'static>>,
    ) -> JsResult<CallbackId> {
        if scope::current_phase() == Some(ScopePhase::Layout)
            && !self.interactive_inline_layout.get()
        {
            return Err(Exception::throw_type(
                ctx,
                &format!(
                    "{method} requires a snapshot to own its handler. For virtual rows, use on_item_click or on_item_secondary_click on the list."
                ),
            ));
        }
        self.callbacks
            .borrow_mut()
            .push(CallbackEntry {
                value: handler,
                view: scope::current_view().map(|view| view.downgrade()),
                application: scope::current_application_generation(),
                registered_in: scope::current_generation(),
            })
            .ok_or_else(|| {
                Exception::throw_type(ctx, &format!("{method} requires an active snapshot build"))
            })
    }
}
