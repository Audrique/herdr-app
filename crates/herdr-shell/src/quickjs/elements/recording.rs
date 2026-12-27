use crate::{
    quickjs::ShellRuntime,
    runtime::{CallbackEntry, scope, scope::ScopePhase},
    view::{
        snapshot::RenderSnapshot,
        spec::{CallbackId, SpecArena, SpecId},
    },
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
        anyhow::ensure!(
            !self.runtime.callbacks.borrow().is_building(),
            "inline renderer cannot nest callback recording"
        );
        self.runtime.interactive_inline_layout.set(true);
        Ok(SnapshotRecording::begin(self.runtime))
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

/// Every published generation belongs to exactly one snapshot. An exception,
/// a null inline renderer or a panic before publication discards its handlers.
pub(in crate::quickjs) struct SnapshotRecording<'a> {
    runtime: &'a Rc<ShellRuntime>,
    generation: u64,
    pending: bool,
}

impl<'a> SnapshotRecording<'a> {
    pub(in crate::quickjs) fn begin(runtime: &'a Rc<ShellRuntime>) -> Self {
        Self {
            runtime,
            generation: runtime.callbacks.borrow_mut().begin(),
            pending: true,
        }
    }

    pub(in crate::quickjs) fn publish(mut self, root: SpecId, arena: SpecArena) -> RenderSnapshot {
        self.runtime.callbacks.borrow_mut().commit();
        self.pending = false;
        RenderSnapshot::new(self.runtime, self.generation, root, arena)
    }
}

impl Drop for SnapshotRecording<'_> {
    fn drop(&mut self) {
        if self.pending {
            self.runtime.callbacks.borrow_mut().abort();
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
